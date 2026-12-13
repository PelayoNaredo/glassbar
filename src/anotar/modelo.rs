//! Lo que no necesita ventanas de la captura anotada: el rectángulo elegido, las anotaciones y su
//! deshacer, la geometría de la flecha, el pixelado sobre un búfer BGRA, dónde va la barra de
//! herramientas y cómo escala la imagen fijada. Todo en píxeles físicos.

/// Punto en píxeles (con decimales: los trazos se suavizan).
pub type P = (f32, f32);

/// Rectángulo de píxeles enteros, `r` y `b` exclusivos.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct R { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

impl R {
    pub const fn new(l: i32, t: i32, r: i32, b: i32) -> R { R { l, t, r, b } }
    pub fn w(&self) -> i32 { (self.r - self.l).max(0) }
    pub fn h(&self) -> i32 { (self.b - self.t).max(0) }
    pub fn vacio(&self) -> bool { self.w() == 0 || self.h() == 0 }
    pub fn contiene(&self, p: P) -> bool { p.0 >= self.l as f32 && p.0 < self.r as f32 && p.1 >= self.t as f32 && p.1 < self.b as f32 }
    /// El rectángulo que abarca un arrastre de `a` a `b` (en cualquier dirección).
    pub fn desde(a: P, b: P) -> R {
        R { l: a.0.min(b.0).floor() as i32, t: a.1.min(b.1).floor() as i32, r: a.0.max(b.0).ceil() as i32, b: a.1.max(b.1).ceil() as i32 }
    }
    /// Intersección (vacía si no se tocan).
    pub fn dentro_de(&self, o: R) -> R {
        let (l, t) = (self.l.max(o.l), self.t.max(o.t));
        R { l, t, r: self.r.min(o.r).max(l), b: self.b.min(o.b).max(t) }
    }
}

/// Herramientas de la barra, en su orden.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Herramienta { Flecha, Rect, Texto, Pixelar, Rotulador }
pub const HERRAMIENTAS: [Herramienta; 5] = [Herramienta::Flecha, Herramienta::Rect, Herramienta::Texto, Herramienta::Pixelar, Herramienta::Rotulador];

#[derive(Clone, PartialEq, Debug)]
pub enum Forma {
    /// De la cola a la punta.
    Flecha(P, P),
    /// Dos esquinas opuestas.
    Rect(P, P),
    /// Esquina de arriba a la izquierda del texto.
    Texto(P, String),
    /// Zona que se pixela (se aplica a la imagen, no se dibuja encima).
    Pixelar(R),
    /// Rotulador a mano alzada.
    Trazo(Vec<P>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Anotacion {
    pub forma: Forma,
    /// 0xRRGGBB
    pub color: u32,
    /// Grosor del trazo en píxeles físicos (el texto mide `grosor * TEXTO`).
    pub grosor: f32,
}

/// Alto de la letra del texto respecto al grosor del trazo.
pub const TEXTO: f32 = 6.5;

impl Anotacion {
    /// ¿Merece quedarse? (un clic sin arrastrar no deja una flecha de un píxel)
    pub fn util(&self) -> bool {
        let lejos = |a: P, b: P, d: f32| (a.0 - b.0).hypot(a.1 - b.1) >= d;
        match &self.forma {
            Forma::Flecha(a, b) => lejos(*a, *b, 6.0),
            Forma::Rect(a, b) => (a.0 - b.0).abs() >= 3.0 && (a.1 - b.1).abs() >= 3.0,
            Forma::Texto(_, t) => !t.trim().is_empty(),
            Forma::Pixelar(r) => r.w() >= 2 && r.h() >= 2,
            Forma::Trazo(v) => v.len() >= 2,
        }
    }
}

/// Las anotaciones de la captura, en orden; deshacer quita la última.
#[derive(Clone, Default, Debug)]
pub struct Lienzo { pub items: Vec<Anotacion> }

impl Lienzo {
    /// Añade la anotación si es útil. `true` si entró.
    pub fn poner(&mut self, a: Anotacion) -> bool {
        if !a.util() { return false; }
        self.items.push(a);
        true
    }
    pub fn deshacer(&mut self) -> Option<Anotacion> { self.items.pop() }
    /// Zonas pixeladas, en orden (se aplican a la imagen antes de dibujar lo demás).
    pub fn pixelados(&self) -> impl Iterator<Item = R> + '_ {
        self.items.iter().filter_map(|a| if let Forma::Pixelar(r) = a.forma { Some(r) } else { None })
    }
}

// ---------------------------------------------------------------- flecha

/// La punta de una flecha y dónde acaba su cuerpo.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Punta {
    /// Fin del cuerpo (en la base de la punta, para que la línea no asome por el vértice).
    pub fin: P,
    /// Vértice, ala izquierda y ala derecha.
    pub tri: [P; 3],
}

/// Geometría de la flecha de `a` a `b` con ese grosor. `None` si es tan corta que no se ve.
pub fn punta(a: P, b: P, grosor: f32) -> Option<Punta> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 2.0 { return None; }
    let (ux, uy) = (dx / len, dy / len);
    // Punta proporcional al grosor, pero nunca más de la mitad de la flecha
    let largo = (grosor * 4.5).max(10.0).min(len * 0.5);
    let ancho = largo * 0.62;
    let base = (b.0 - ux * largo, b.1 - uy * largo);
    let (nx, ny) = (-uy, ux);
    Some(Punta {
        fin: (base.0 + ux * largo * 0.25, base.1 + uy * largo * 0.25),
        tri: [b, (base.0 + nx * ancho, base.1 + ny * ancho), (base.0 - nx * ancho, base.1 - ny * ancho)],
    })
}

// ---------------------------------------------------------------- búferes BGRA

/// Pixela la zona `r` (recortada a la imagen) de un búfer BGRA de `w`×`h`: cada bloque de
/// `bloque`×`bloque` toma la media de sus píxeles. Los bloques empiezan en la esquina de la zona.
pub fn pixelar(px: &mut [u8], w: usize, h: usize, r: R, bloque: usize) {
    let r = r.dentro_de(R::new(0, 0, w as i32, h as i32));
    if r.vacio() || px.len() < w * h * 4 { return; }
    let bloque = bloque.max(1);
    let mut y0 = r.t as usize;
    while y0 < r.b as usize {
        let y1 = (y0 + bloque).min(r.b as usize);
        let mut x0 = r.l as usize;
        while x0 < r.r as usize {
            let x1 = (x0 + bloque).min(r.r as usize);
            let mut suma = [0u64; 4];
            for y in y0..y1 {
                for p in px[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    for c in 0..4 { suma[c] += p[c] as u64; }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let media = suma.map(|s| ((s + n / 2) / n) as u8);
            for y in y0..y1 {
                for p in px[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact_mut(4) { p.copy_from_slice(&media); }
            }
            x0 = x1;
        }
        y0 = y1;
    }
}

/// Copia la zona `r` (recortada a la imagen) de un búfer BGRA de `w`×`h`.
pub fn recortar(px: &[u8], w: usize, h: usize, r: R) -> Vec<u8> {
    let r = r.dentro_de(R::new(0, 0, w as i32, h as i32));
    let mut out = Vec::with_capacity(r.w() as usize * r.h() as usize * 4);
    for y in r.t as usize..r.b as usize {
        out.extend_from_slice(&px[(y * w + r.l as usize) * 4..(y * w + r.r as usize) * 4]);
    }
    out
}

/// Lado del bloque del pixelado a una escala de pantalla.
pub fn bloque(s: f32) -> usize { (10.0 * s).round().max(6.0) as usize }

// ---------------------------------------------------------------- colocación

/// «1280 × 720»
pub fn medidas(r: R) -> String { format!("{} × {}", r.w(), r.h()) }

/// Esquina de la barra de herramientas (`bw`×`bh`) para la selección `sel` en el monitor `mon`:
/// centrada debajo; si no cabe, encima; si tampoco, dentro, abajo. Siempre dentro del monitor.
pub fn sitio_barra(sel: R, bw: i32, bh: i32, mon: R, gap: i32) -> (i32, i32) {
    let x = (sel.l + sel.w() / 2 - bw / 2).min(mon.r - gap - bw).max(mon.l + gap);
    let y = if sel.b + gap + bh <= mon.b - gap { sel.b + gap }
        else if sel.t - gap - bh >= mon.t + gap { sel.t - gap - bh }
        else { (sel.b - gap - bh).min(mon.b - gap - bh) };
    (x, y.max(mon.t + gap))
}

/// Esquina de la etiqueta de medidas (`lw`×`lh`): encima de la selección, a la izquierda; si no
/// cabe, dentro, arriba a la izquierda.
pub fn sitio_medidas(sel: R, lw: i32, lh: i32, mon: R, gap: i32) -> (i32, i32) {
    let x = sel.l.min(mon.r - lw).max(mon.l);
    let y = if sel.t - gap - lh >= mon.t { sel.t - gap - lh } else { sel.t + gap };
    (x, y)
}

// ---------------------------------------------------------------- barra de herramientas

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boton { Herr(Herramienta), Color(usize), Deshacer, Copiar, Guardar, Fijar, Cerrar }

/// Botones de la barra con su caja (izq, arriba, der, abajo) relativa a la barra, y su tamaño.
pub fn barra(s: f32, colores: usize) -> (Vec<(Boton, [f32; 4])>, f32, f32) {
    let (pad, lado, hueco, sep, color) = (6.0 * s, 32.0 * s, 2.0 * s, 13.0 * s, 24.0 * s);
    let mut v = Vec::new();
    let mut x = pad;
    let mut poner = |b: Boton, ancho: f32, x: &mut f32| { v.push((b, [*x, pad, *x + ancho, pad + lado])); *x += ancho + hueco; };
    for h in HERRAMIENTAS { poner(Boton::Herr(h), lado, &mut x); }
    x += sep;
    for i in 0..colores { poner(Boton::Color(i), color, &mut x); }
    x += sep;
    poner(Boton::Deshacer, lado, &mut x);
    x += sep;
    for b in [Boton::Copiar, Boton::Guardar, Boton::Fijar, Boton::Cerrar] { poner(b, lado, &mut x); }
    (v, (x - hueco + pad).round(), (lado + 2.0 * pad).round())
}

/// Botón bajo el punto (relativo a la barra).
pub fn boton_en(botones: &[(Boton, [f32; 4])], p: P) -> Option<Boton> {
    botones.iter().find(|(_, r)| p.0 >= r[0] && p.0 < r[2] && p.1 >= r[1] && p.1 < r[3]).map(|(b, _)| *b)
}

/// Los colores: el acento primero y luego rojo, amarillo, blanco y negro. Si el acento ya es
/// rojizo, el rojo se cambia por verde (para no tener dos casi iguales).
pub fn paleta(acento: u32) -> [u32; 5] {
    const ROJO: u32 = 0xFF3B30;
    let d = |a: u32, b: u32| (0..3).map(|i| (((a >> (i * 8)) & 0xFF) as i32 - ((b >> (i * 8)) & 0xFF) as i32).abs()).sum::<i32>();
    let segundo = if d(acento, ROJO) < 120 { 0x34C759 } else { ROJO };
    [acento & 0xFF_FFFF, segundo, 0xFFCC00, 0xFFFFFF, 0x1C1C1E]
}

// ---------------------------------------------------------------- imagen fijada

/// Lado máximo de la imagen fijada al ampliar (píxeles).
pub const LADO_MAX: f32 = 8192.0;

/// Escala tras girar la rueda `muescas` (positivas amplían) para una imagen de `w`×`h`: un 10 %
/// por muesca, entre el 10 % y 8×, y sin pasar de `LADO_MAX` por lado.
pub fn escala_rueda(s: f32, muescas: f32, w: u32, h: u32) -> f32 {
    let tope = (LADO_MAX / w.max(h).max(1) as f32).min(8.0);
    (s * 1.1f32.powf(muescas)).clamp(0.1, tope.max(0.1))
}

/// Nueva esquina de la ventana para que el punto bajo el cursor no se mueva al pasar de la escala
/// `s0` a `s1`.
pub fn ancla(pos: (i32, i32), cursor: (i32, i32), s0: f32, s1: f32) -> (i32, i32) {
    let k = s1 / s0;
    let f = |p: i32, c: i32| (c as f32 - (c - p) as f32 * k).round() as i32;
    (f(pos.0, cursor.0), f(pos.1, cursor.1))
}

// ---------------------------------------------------------------- el editor (sin ventanas)

/// Teclas que entiende el editor (códigos virtuales de Windows).
pub mod vk {
    pub const ESC: u16 = 0x1B;
    pub const INTRO: u16 = 0x0D;
    pub const RETROCESO: u16 = 0x08;
    pub const C: u16 = 0x43;
    pub const S: u16 = 0x53;
    pub const Z: u16 = 0x5A;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fase { Elegir, Editar }

/// Lo que pide el editor al terminar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Accion { Cerrar, Copiar, Guardar, Fijar }

/// Estado de la capa: elegir la zona y anotarla. Coordenadas de la imagen congelada.
#[derive(Clone, Debug)]
pub struct Editor {
    pub w: i32,
    pub h: i32,
    /// Monitores (en coordenadas de la imagen); el primero es el de respaldo.
    pub monitores: Vec<R>,
    /// Escala de la interfaz (DPI / 96).
    pub s: f32,
    pub fase: Fase,
    pub sel: R,
    /// Arrastre de la selección en curso (desde dónde).
    pub inicio: Option<P>,
    pub herr: Herramienta,
    pub color: usize,
    pub paleta: [u32; 5],
    pub lienzo: Lienzo,
    /// Anotación que se está dibujando.
    pub actual: Option<Anotacion>,
    /// Texto que se está escribiendo (esquina y lo escrito).
    pub texto: Option<(P, String)>,
    pub hover: Option<Boton>,
    pub raton: P,
    /// Donde empezó la anotación en curso.
    pub ancla: P,
}

impl Editor {
    pub fn new(w: i32, h: i32, monitores: Vec<R>, s: f32, paleta: [u32; 5]) -> Editor {
        let monitores = if monitores.is_empty() { vec![R::new(0, 0, w, h)] } else { monitores };
        Editor {
            w, h, monitores, s, fase: Fase::Elegir, sel: R::default(), inicio: None, herr: Herramienta::Flecha, color: 0, paleta,
            lienzo: Lienzo::default(), actual: None, texto: None, hover: None, raton: (0.0, 0.0), ancla: (0.0, 0.0),
        }
    }

    pub fn monitor_de(&self, p: P) -> R { *self.monitores.iter().find(|m| m.contiene(p)).unwrap_or(&self.monitores[0]) }
    pub fn grosor(&self) -> f32 { (3.0 * self.s).max(2.0) }
    pub fn tinta(&self) -> u32 { self.paleta[self.color.min(self.paleta.len() - 1)] }

    /// Botones de la barra en coordenadas de la imagen, y la caja de la barra.
    pub fn barra(&self) -> (Vec<(Boton, [f32; 4])>, [f32; 4]) {
        let (b, bw, bh) = barra(self.s, self.paleta.len());
        let c = (self.sel.l as f32 + self.sel.w() as f32 / 2.0, self.sel.t as f32 + self.sel.h() as f32 / 2.0);
        let (x, y) = sitio_barra(self.sel, bw as i32, bh as i32, self.monitor_de(c), (8.0 * self.s).round() as i32);
        let (x, y) = (x as f32, y as f32);
        (b.into_iter().map(|(k, r)| (k, [r[0] + x, r[1] + y, r[2] + x, r[3] + y])).collect(), [x, y, x + bw, y + bh])
    }

    fn en_barra(&self, p: P) -> Option<Option<Boton>> {
        if self.fase != Fase::Editar { return None; }
        let (b, caja) = self.barra();
        (p.0 >= caja[0] && p.0 < caja[2] && p.1 >= caja[1] && p.1 < caja[3]).then(|| boton_en(&b, p))
    }

    /// ¿El ratón está sobre la barra? (para el cursor)
    pub fn sobre_barra(&self, p: P) -> bool { self.en_barra(p).is_some() }

    fn confirmar_texto(&mut self) {
        if let Some((p, t)) = self.texto.take() {
            let a = Anotacion { forma: Forma::Texto(p, t), color: self.tinta(), grosor: self.grosor() };
            self.lienzo.poner(a);
        }
    }

    fn dentro(&self, p: P) -> P {
        (p.0.clamp(self.sel.l as f32, self.sel.r as f32 - 1.0), p.1.clamp(self.sel.t as f32, self.sel.b as f32 - 1.0))
    }

    pub fn abajo(&mut self, p: P) -> Option<Accion> {
        self.raton = p;
        if self.fase == Fase::Elegir { self.inicio = Some(p); self.sel = R::default(); return None; }
        if let Some(b) = self.en_barra(p) {
            match b? {
                Boton::Herr(h) => { self.confirmar_texto(); self.herr = h; }
                Boton::Color(i) => self.color = i,
                Boton::Deshacer => self.deshacer(),
                Boton::Copiar => { self.confirmar_texto(); return Some(Accion::Copiar); }
                Boton::Guardar => { self.confirmar_texto(); return Some(Accion::Guardar); }
                Boton::Fijar => { self.confirmar_texto(); return Some(Accion::Fijar); }
                Boton::Cerrar => return Some(Accion::Cerrar),
            }
            return None;
        }
        let habia_texto = self.texto.is_some();
        self.confirmar_texto();
        if !self.sel.contiene(p) {
            // Fuera de la zona y sin nada dibujado: se vuelve a elegir
            if self.lienzo.items.is_empty() && !habia_texto { self.fase = Fase::Elegir; self.inicio = Some(p); self.sel = R::default(); }
            return None;
        }
        let forma = match self.herr {
            Herramienta::Texto => { self.texto = Some((p, String::new())); return None; }
            Herramienta::Flecha => Forma::Flecha(p, p),
            Herramienta::Rect => Forma::Rect(p, p),
            Herramienta::Pixelar => Forma::Pixelar(R::desde(p, p)),
            Herramienta::Rotulador => Forma::Trazo(vec![p]),
        };
        self.ancla = p;
        self.actual = Some(Anotacion { forma, color: self.tinta(), grosor: self.grosor() });
        None
    }

    /// El ratón se movió. `true` si hay que repintar.
    pub fn mueve(&mut self, p: P) -> bool {
        self.raton = p;
        let hover = self.en_barra(p).flatten();
        let mut cambia = hover != self.hover;
        self.hover = hover;
        if self.fase == Fase::Elegir {
            if let Some(a) = self.inicio {
                self.sel = R::desde(a, p).dentro_de(R::new(0, 0, self.w, self.h));
                cambia = true;
            }
            // Sin arrastre, la pista sigue al monitor del ratón
            return cambia || self.inicio.is_none();
        }
        let q = self.dentro(p);
        if let Some(a) = &mut self.actual {
            match &mut a.forma {
                Forma::Flecha(_, b) | Forma::Rect(_, b) => *b = q,
                // Con el puntero sin limitar y recortado a la zona: así llega hasta el último píxel
                // (`q` se queda en `sel.r - 1` y dejaría una franja de 1 px sin tapar)
                Forma::Pixelar(r) => *r = R::desde(self.ancla, p).dentro_de(self.sel),
                Forma::Trazo(v) => if v.last().is_none_or(|u| (u.0 - q.0).hypot(u.1 - q.1) >= 1.5) { v.push(q) },
                Forma::Texto(..) => {}
            }
            cambia = true;
        }
        cambia
    }

    pub fn arriba(&mut self, p: P) {
        self.raton = p;
        if self.fase == Fase::Elegir {
            if self.inicio.take().is_some() {
                // Un clic sin arrastrar: el monitor entero
                if self.sel.w() < 6 || self.sel.h() < 6 { self.sel = self.monitor_de(p).dentro_de(R::new(0, 0, self.w, self.h)); }
                self.fase = Fase::Editar;
            }
            return;
        }
        if let Some(a) = self.actual.take() { self.lienzo.poner(a); }
    }

    pub fn deshacer(&mut self) {
        if self.texto.take().is_some() { return; }
        self.lienzo.deshacer();
    }

    /// Tecla pulsada (`ctrl`: con Control).
    pub fn tecla(&mut self, k: u16, ctrl: bool) -> Option<Accion> {
        match (k, ctrl) {
            (vk::ESC, _) => {
                if self.texto.take().is_some() || self.actual.take().is_some() { return None; }
                return Some(Accion::Cerrar);
            }
            (vk::RETROCESO, false) => if let Some((_, t)) = &mut self.texto { t.pop(); },
            (vk::INTRO, false) => {
                if self.texto.is_some() { self.confirmar_texto(); } else if self.fase == Fase::Editar { return Some(Accion::Copiar); }
            }
            (vk::Z, true) => self.deshacer(),
            (vk::C, true) if self.fase == Fase::Editar => { self.confirmar_texto(); return Some(Accion::Copiar); }
            (vk::S, true) if self.fase == Fase::Editar => { self.confirmar_texto(); return Some(Accion::Guardar); }
            _ => {}
        }
        None
    }

    /// Carácter escrito (solo cuenta si se está escribiendo un texto).
    pub fn caracter(&mut self, c: char) -> bool {
        match &mut self.texto {
            Some((_, t)) if !c.is_control() && t.chars().count() < 200 => { t.push(c); true }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(f: Forma) -> Anotacion { Anotacion { forma: f, color: 0xFF0000, grosor: 3.0 } }

    #[test]
    fn el_arrastre_vale_en_cualquier_direccion() {
        assert_eq!(R::desde((10.0, 20.0), (50.5, 80.0)), R::new(10, 20, 51, 80));
        assert_eq!(R::desde((50.0, 80.0), (10.0, 20.0)), R::new(10, 20, 50, 80));
        assert_eq!(R::new(10, 20, 50, 80).w(), 40);
        assert!(R::desde((5.0, 5.0), (5.0, 9.0)).vacio());
        assert_eq!(R::new(-10, -10, 30, 30).dentro_de(R::new(0, 0, 20, 20)), R::new(0, 0, 20, 20));
        assert!(R::new(0, 0, 5, 5).dentro_de(R::new(10, 10, 20, 20)).vacio());
    }

    #[test]
    fn deshacer_quita_la_ultima_y_lo_inutil_no_entra() {
        let mut l = Lienzo::default();
        assert!(l.poner(a(Forma::Flecha((0.0, 0.0), (40.0, 30.0)))));
        assert!(l.poner(a(Forma::Pixelar(R::new(0, 0, 20, 20)))));
        assert!(l.poner(a(Forma::Texto((5.0, 5.0), "Hola".into()))));
        // Un clic sin arrastre, un texto en blanco o un trazo de un punto no cuentan
        assert!(!l.poner(a(Forma::Flecha((3.0, 3.0), (4.0, 4.0)))));
        assert!(!l.poner(a(Forma::Texto((5.0, 5.0), "  ".into()))));
        assert!(!l.poner(a(Forma::Trazo(vec![(1.0, 1.0)]))));
        assert!(!l.poner(a(Forma::Rect((0.0, 0.0), (50.0, 1.0)))));
        assert_eq!(l.items.len(), 3);
        assert_eq!(l.pixelados().collect::<Vec<_>>(), vec![R::new(0, 0, 20, 20)]);
        assert!(matches!(l.deshacer().map(|a| a.forma), Some(Forma::Texto(..))));
        assert!(matches!(l.deshacer().map(|a| a.forma), Some(Forma::Pixelar(..))));
        assert_eq!(l.pixelados().count(), 0);
        assert!(l.deshacer().is_some());
        assert!(l.deshacer().is_none());
    }

    #[test]
    fn la_punta_esta_en_su_sitio_y_es_simetrica() {
        let p = punta((0.0, 0.0), (100.0, 0.0), 4.0).unwrap();
        assert_eq!(p.tri[0], (100.0, 0.0));
        let largo = 18.0;
        // Las alas a la misma distancia del eje, a los lados, a `largo` del vértice
        assert!((p.tri[1].0 - (100.0 - largo)).abs() < 1e-4 && (p.tri[2].0 - (100.0 - largo)).abs() < 1e-4);
        assert!((p.tri[1].1 + p.tri[2].1).abs() < 1e-4 && p.tri[1].1.abs() > 5.0);
        // El cuerpo acaba dentro de la punta, antes del vértice
        assert!(p.fin.0 > 100.0 - largo && p.fin.0 < 100.0);
        // En diagonal, el vértice sigue siendo el destino y las alas equidistan de él
        let q = punta((10.0, 10.0), (70.0, 90.0), 3.0).unwrap();
        let d = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
        assert_eq!(q.tri[0], (70.0, 90.0));
        assert!((d(q.tri[0], q.tri[1]) - d(q.tri[0], q.tri[2])).abs() < 1e-3);
    }

    #[test]
    fn flecha_corta_no_se_pasa_de_largo() {
        assert!(punta((0.0, 0.0), (1.0, 1.0), 3.0).is_none());
        // Punta como mucho la mitad de la flecha
        let p = punta((0.0, 0.0), (12.0, 0.0), 10.0).unwrap();
        assert!((p.tri[1].0 - 6.0).abs() < 1e-4);
    }

    /// Imagen de prueba: cada píxel B = x, G = y, R = 7, A = 255.
    fn img(w: usize, h: usize) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h { for x in 0..w { v.extend_from_slice(&[x as u8, y as u8, 7, 255]); } }
        v
    }

    #[test]
    fn pixelar_hace_bloques_de_la_media_y_no_toca_lo_de_fuera() {
        let (w, h) = (10, 8);
        let mut px = img(w, h);
        let antes = px.clone();
        pixelar(&mut px, w, h, R::new(2, 2, 6, 6), 2);
        let en = |px: &[u8], x: usize, y: usize| px[(y * w + x) * 4..][..4].to_vec();
        // Bloque (2..4, 2..4): media de x = 2,5 y de y = 2,5 → 3 (redondeo)
        for (x, y) in [(2, 2), (3, 2), (2, 3), (3, 3)] { assert_eq!(en(&px, x, y), vec![3, 3, 7, 255]); }
        // Bloque (4..6, 4..6)
        assert_eq!(en(&px, 5, 5), vec![5, 5, 7, 255]);
        // Fuera de la zona, igual que antes
        for (x, y) in [(1, 2), (6, 2), (2, 1), (2, 6), (9, 7), (0, 0)] { assert_eq!(en(&px, x, y), en(&antes, x, y)); }
    }

    #[test]
    fn pixelar_en_el_borde_recorta_y_hace_bloques_parciales() {
        let (w, h) = (5, 5);
        let mut px = img(w, h);
        pixelar(&mut px, w, h, R::new(3, 3, 50, 50), 4);
        // Zona 3..5 × 3..5 (un bloque parcial de 2×2): media 3,5 → 4
        assert_eq!(&px[(4 * w + 4) * 4..][..4], &[4, 4, 7, 255]);
        assert_eq!(&px[(3 * w + 3) * 4..][..4], &[4, 4, 7, 255]);
        assert_eq!(&px[(2 * w + 2) * 4..][..4], &[2, 2, 7, 255]);
        // Zona fuera de la imagen o búfer corto: no pasa nada
        let copia = px.clone();
        pixelar(&mut px, w, h, R::new(20, 20, 30, 30), 4);
        pixelar(&mut px[..8], w, h, R::new(0, 0, 5, 5), 4);
        assert_eq!(px, copia);
    }

    #[test]
    fn recortar_copia_la_zona() {
        let (w, h) = (6, 4);
        let px = img(w, h);
        let c = recortar(&px, w, h, R::new(2, 1, 4, 3));
        assert_eq!(c.len(), 2 * 2 * 4);
        assert_eq!(&c[..4], &[2, 1, 7, 255]);
        assert_eq!(&c[12..16], &[3, 2, 7, 255]);
        assert_eq!(recortar(&px, w, h, R::new(5, 3, 99, 99)).len(), 4);
    }

    const MON: R = R::new(0, 0, 1920, 1080);

    #[test]
    fn la_barra_va_debajo_encima_o_dentro() {
        // Debajo, centrada
        assert_eq!(sitio_barra(R::new(500, 200, 900, 500), 400, 44, MON, 10), (500, 510));
        // Pegada abajo: encima
        assert_eq!(sitio_barra(R::new(500, 600, 900, 1075), 400, 44, MON, 10), (500, 546));
        // Pantalla entera: dentro, abajo
        assert_eq!(sitio_barra(MON, 400, 44, MON, 10), (760, 1026));
        // Contra el borde izquierdo o derecho: no se sale
        assert_eq!(sitio_barra(R::new(0, 100, 40, 140), 400, 44, MON, 10).0, 10);
        assert_eq!(sitio_barra(R::new(1900, 100, 1920, 140), 400, 44, MON, 10).0, 1510);
        // Monitor a la izquierda, con coordenadas negativas
        let m2 = R::new(-1280, 0, 0, 1024);
        let (x, y) = sitio_barra(R::new(-1280, 0, 0, 1024), 400, 44, m2, 10);
        assert!(x >= m2.l && x + 400 <= m2.r && y >= m2.t && y + 44 <= m2.b);
    }

    #[test]
    fn medidas_encima_o_dentro() {
        assert_eq!(medidas(R::new(10, 10, 1290, 730)), "1280 × 720");
        assert_eq!(sitio_medidas(R::new(100, 100, 300, 300), 80, 24, MON, 6), (100, 70));
        assert_eq!(sitio_medidas(R::new(100, 10, 300, 300), 80, 24, MON, 6), (100, 16));
        assert_eq!(sitio_medidas(R::new(1900, 100, 1920, 300), 80, 24, MON, 6).0, 1840);
    }

    #[test]
    fn la_barra_tiene_todos_los_botones_sin_solaparse() {
        for s in [1.0, 1.5, 2.0] {
            let (b, w, h) = barra(s, 5);
            assert_eq!(b.len(), 5 + 5 + 1 + 4);
            for (i, (_, r)) in b.iter().enumerate() {
                assert!(r[0] >= 0.0 && r[2] <= w && r[1] >= 0.0 && r[3] <= h);
                if let Some((_, n)) = b.get(i + 1) { assert!(n[0] >= r[2], "se solapan"); }
            }
            let (_, r) = b[0];
            assert_eq!(boton_en(&b, ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)), Some(Boton::Herr(Herramienta::Flecha)));
            let (_, r) = b[b.len() - 1];
            assert_eq!(boton_en(&b, (r[0] + 1.0, r[1] + 1.0)), Some(Boton::Cerrar));
            assert_eq!(boton_en(&b, (1.0, 1.0)), None);
        }
    }

    #[test]
    fn paleta_con_acento_y_sin_repetir_rojo() {
        let p = paleta(0x3B82F5);
        assert_eq!(p[0], 0x3B82F5);
        assert_eq!(p[1], 0xFF3B30);
        // Acento rojo de Glassbar: el segundo pasa a verde
        assert_eq!(paleta(0xEF4444)[1], 0x34C759);
        assert_eq!(paleta(0xFF3B30)[0], 0xFF3B30);
    }

    #[test]
    fn la_rueda_escala_con_topes() {
        assert!((escala_rueda(1.0, 1.0, 800, 600) - 1.1).abs() < 1e-5);
        assert!((escala_rueda(1.0, -1.0, 800, 600) - 1.0 / 1.1).abs() < 1e-5);
        assert_eq!(escala_rueda(0.1, -5.0, 800, 600), 0.1);
        assert_eq!(escala_rueda(7.9, 5.0, 800, 600), 8.0);
        // Imagen grande: no pasa de LADO_MAX por lado
        assert!((escala_rueda(2.0, 3.0, 4096, 2160) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn al_escalar_el_punto_del_cursor_no_se_mueve() {
        // Ventana en (100, 100), cursor en (300, 200): al doblar, lo que había en el cursor sigue ahí
        assert_eq!(ancla((100, 100), (300, 200), 1.0, 2.0), (-100, 0));
        assert_eq!(ancla((100, 100), (100, 100), 1.0, 3.0), (100, 100));
        assert_eq!(ancla((-100, 0), (300, 200), 2.0, 1.0), (100, 100));
    }

    fn editor() -> Editor { Editor::new(1920, 1080, vec![MON], 1.0, paleta(0x3B82F5)) }

    /// Arrastre de `a` a `b` (abajo, movimiento, arriba).
    fn arrastrar(e: &mut Editor, a: P, b: P) -> Option<Accion> {
        let r = e.abajo(a);
        e.mueve(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        e.mueve(b);
        e.arriba(b);
        r
    }

    fn pulsar(e: &mut Editor, b: Boton) -> Option<Accion> {
        let (bs, _) = e.barra();
        let r = bs.iter().find(|(k, _)| *k == b).unwrap().1;
        let p = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        e.mueve(p);
        let x = e.abajo(p);
        e.arriba(p);
        x
    }

    #[test]
    fn elegir_zona_arrastrando_o_con_un_clic() {
        let mut e = editor();
        arrastrar(&mut e, (100.0, 100.0), (500.0, 400.0));
        assert_eq!((e.fase, e.sel), (Fase::Editar, R::new(100, 100, 500, 400)));
        // Un clic: el monitor entero
        let mut e = editor();
        arrastrar(&mut e, (300.0, 300.0), (301.0, 301.0));
        assert_eq!(e.sel, MON);
        // El arrastre no sale de la imagen
        let mut e = editor();
        arrastrar(&mut e, (1800.0, 1000.0), (2500.0, 1500.0));
        assert_eq!(e.sel, R::new(1800, 1000, 1920, 1080));
        // Esc antes de elegir cierra
        assert_eq!(editor().tecla(vk::ESC, false), Some(Accion::Cerrar));
    }

    #[test]
    fn dibujar_deshacer_y_acabar() {
        let mut e = editor();
        arrastrar(&mut e, (100.0, 100.0), (900.0, 700.0));
        // Flecha (herramienta de serie) que se sale de la zona: se queda en el borde
        arrastrar(&mut e, (200.0, 200.0), (1500.0, 300.0));
        assert_eq!(e.lienzo.items.len(), 1);
        assert!(matches!(e.lienzo.items[0].forma, Forma::Flecha(_, (x, _)) if x == 899.0));
        assert_eq!(e.lienzo.items[0].color, 0x3B82F5);
        // Pixelar con otro color, de abajo arriba
        pulsar(&mut e, Boton::Herr(Herramienta::Pixelar));
        pulsar(&mut e, Boton::Color(1));
        arrastrar(&mut e, (400.0, 400.0), (300.0, 350.0));
        assert_eq!(e.lienzo.pixelados().collect::<Vec<_>>(), vec![R::new(300, 350, 400, 400)]);
        // Rotulador
        pulsar(&mut e, Boton::Herr(Herramienta::Rotulador));
        arrastrar(&mut e, (150.0, 600.0), (250.0, 650.0));
        assert!(matches!(&e.lienzo.items[2].forma, Forma::Trazo(v) if v.len() == 3));
        assert_eq!(e.lienzo.items[2].color, 0xFF3B30);
        // Ctrl+Z y el botón deshacen
        e.tecla(vk::Z, true);
        pulsar(&mut e, Boton::Deshacer);
        assert_eq!(e.lienzo.items.len(), 1);
        // Copiar, guardar y fijar acaban; Esc también
        assert_eq!(e.tecla(vk::C, true), Some(Accion::Copiar));
        assert_eq!(e.tecla(vk::S, true), Some(Accion::Guardar));
        assert_eq!(pulsar(&mut e, Boton::Fijar), Some(Accion::Fijar));
        assert_eq!(e.tecla(vk::ESC, false), Some(Accion::Cerrar));
    }

    #[test]
    fn pixelar_hasta_mas_alla_del_borde_tapa_la_ultima_fila_y_columna() {
        let mut e = editor();
        arrastrar(&mut e, (100.0, 100.0), (400.0, 300.0));
        pulsar(&mut e, Boton::Herr(Herramienta::Pixelar));
        // Hacia abajo a la derecha, saliéndose de la zona
        arrastrar(&mut e, (350.0, 250.0), (900.0, 800.0));
        // Hacia arriba a la izquierda, saliéndose también
        arrastrar(&mut e, (150.0, 150.0), (-50.0, -50.0));
        assert_eq!(e.lienzo.pixelados().collect::<Vec<_>>(), vec![R::new(350, 250, 400, 300), R::new(100, 100, 150, 150)]);
        // Rasterizado: el borde derecho e inferior son exclusivos, así que el último píxel de la zona
        // (399, 299) queda tapado y el de fuera (400, 300) no
        let (w, h) = (420usize, 320usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w { px[(y * w + x) * 4] = ((x * 7 + y * 13) % 256) as u8; } }
        let antes = px.clone();
        for r in e.lienzo.pixelados() { pixelar(&mut px, w, h, r, 10); }
        let b = |px: &[u8], x: usize, y: usize| px[(y * w + x) * 4];
        // Cada bloque de 10×10 de la zona (350..400, 250..300) es uniforme, incluido el que toca el borde
        for (x, y) in [(399, 299), (399, 290), (390, 299)] { assert_eq!(b(&px, x, y), b(&px, 390, 290), "({x}, {y}) sin tapar"); }
        // (antes el bloque no era uniforme: el último píxel sí ha cambiado de grupo)
        assert_ne!(b(&antes, 399, 299), b(&antes, 390, 290));
        // Fuera de la zona, intacto
        for (x, y) in [(400, 299), (399, 300), (400, 300)] { assert_eq!(b(&px, x, y), b(&antes, x, y)); }
    }

    #[test]
    fn escribir_texto() {
        let mut e = editor();
        arrastrar(&mut e, (100.0, 100.0), (900.0, 700.0));
        pulsar(&mut e, Boton::Herr(Herramienta::Texto));
        e.abajo((300.0, 300.0));
        e.arriba((300.0, 300.0));
        for c in "Holaa".chars() { e.caracter(c); }
        // Ctrl+Z llega también como carácter de control: no se escribe
        assert!(!e.caracter('\u{1A}'));
        e.tecla(vk::RETROCESO, false);
        // Esc con un texto a medias solo lo descarta
        let mut e2 = e.clone();
        assert_eq!(e2.tecla(vk::ESC, false), None);
        assert!(e2.lienzo.items.is_empty() && e2.texto.is_none());
        // Intro lo deja puesto; un clic en otro sitio empieza otro
        e.tecla(vk::INTRO, false);
        assert!(matches!(&e.lienzo.items[0].forma, Forma::Texto(p, t) if *p == (300.0, 300.0) && t == "Hola"));
        e.abajo((400.0, 500.0));
        e.caracter('x');
        // Copiar confirma el texto a medias
        assert_eq!(e.tecla(vk::C, true), Some(Accion::Copiar));
        assert_eq!(e.lienzo.items.len(), 2);
        // Sin texto, Intro copia
        assert_eq!(e.tecla(vk::INTRO, false), Some(Accion::Copiar));
    }

    #[test]
    fn clic_fuera_vuelve_a_elegir_solo_sin_dibujos() {
        let mut e = editor();
        arrastrar(&mut e, (100.0, 100.0), (400.0, 400.0));
        arrastrar(&mut e, (600.0, 600.0), (900.0, 800.0));
        assert_eq!((e.fase, e.sel), (Fase::Editar, R::new(600, 600, 900, 800)));
        arrastrar(&mut e, (650.0, 650.0), (700.0, 700.0));
        assert_eq!(e.lienzo.items.len(), 1);
        // Con algo dibujado, un clic fuera no pierde el trabajo
        arrastrar(&mut e, (100.0, 100.0), (200.0, 200.0));
        assert_eq!((e.fase, e.sel, e.lienzo.items.len()), (Fase::Editar, R::new(600, 600, 900, 800), 1));
    }

    #[test]
    fn bloque_crece_con_la_escala() {
        assert_eq!(bloque(1.0), 10);
        assert_eq!(bloque(1.5), 15);
        assert_eq!(bloque(0.3), 6);
    }
}
