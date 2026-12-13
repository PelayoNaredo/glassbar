//! Lógica pura del Alt+Tab propio (sin Windows, todo con pruebas): qué hacer con cada tecla que ve el
//! gancho de teclado (tragársela o dejarla pasar, y qué pedirle al selector), en qué orden van las
//! ventanas y cuál se elige al abrir, y cómo se colocan las miniaturas en el panel según cuántas hay y
//! lo ancha que es la pantalla.
//!
//! La regla de oro del gancho: fuera de Alt+Tab no se traga NADA. Solo se comen el Tab (y la tecla de
//! encima, para «la misma app») con Alt pulsado, y, con el selector abierto, las teclas que lo manejan
//! (Tab, flechas, Intro, Esc) y su soltar. Alt nunca: Windows tiene que ver su soltar o se quedaría
//! «pulsada».

// ---------------------------------------------------------------- teclas
const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
/// Código de posición de la tecla de encima de Tab (º en español, ` en inglés): como en macOS, cuenta la
/// tecla por su sitio, no por lo que escribe (así vale con cualquier distribución).
const SC_ENCIMA_TAB: u32 = 0x29;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tecla { Alt, Shift, Mod, Tab, Encima, Esc, Intro, Izq, Der, Arriba, Abajo, Otra }

impl Tecla {
    fn bit(self) -> u16 { 1 << (self as u16) }
}

/// Qué tecla es (código virtual y código de posición del gancho).
pub(crate) fn tecla(vk: u32, scan: u32) -> Tecla {
    match vk {
        VK_MENU | VK_LMENU | VK_RMENU => Tecla::Alt,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Tecla::Shift,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_LWIN | VK_RWIN => Tecla::Mod,
        VK_TAB => Tecla::Tab,
        VK_ESCAPE => Tecla::Esc,
        VK_RETURN => Tecla::Intro,
        VK_LEFT => Tecla::Izq,
        VK_RIGHT => Tecla::Der,
        VK_UP => Tecla::Arriba,
        VK_DOWN => Tecla::Abajo,
        _ if scan == SC_ENCIMA_TAB => Tecla::Encima,
        _ => Tecla::Otra,
    }
}

/// Una pulsación o suelta tal como la ve el gancho: la tecla, si va hacia abajo, si Alt estaba pulsada
/// (lo dice Windows en la propia pulsación: no depende de haber visto el Alt), si Mayús lo estaba y si
/// la inyectó un programa (las nuestras y las de otros: nunca se tocan).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ev { pub tecla: Tecla, pub abajo: bool, pub alt: bool, pub shift: bool, pub inyectada: bool }

/// Lo que se le pide al selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orden { Nada, Abrir { atras: bool, misma_app: bool }, Siguiente, Anterior, Elegir, Cancelar }

impl Orden {
    /// Para ir en el WPARAM de un mensaje (y volver).
    pub fn codigo(self) -> usize {
        match self {
            Orden::Nada => 0, Orden::Siguiente => 1, Orden::Anterior => 2, Orden::Elegir => 3, Orden::Cancelar => 4,
            Orden::Abrir { atras, misma_app } => 8 | (atras as usize) | ((misma_app as usize) << 1),
        }
    }
    pub fn de_codigo(c: usize) -> Orden {
        match c {
            1 => Orden::Siguiente, 2 => Orden::Anterior, 3 => Orden::Elegir, 4 => Orden::Cancelar,
            c if c & 8 != 0 => Orden::Abrir { atras: c & 1 != 0, misma_app: c & 2 != 0 },
            _ => Orden::Nada,
        }
    }
}

/// La máquina de estados del gancho: si el selector está abierto, y qué teclas se tragó al pulsarlas
/// (su soltar también se lo come, para que la app no vea un soltar sin pulsar).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Teclas { abierto: bool, comer: u16 }

impl Teclas {
    pub const fn nueva() -> Teclas { Teclas { abierto: false, comer: 0 } }
    #[cfg(test)]
    pub fn abierto(&self) -> bool { self.abierto }

    /// Un paso: (¿tragársela?, qué pedir). `permitido`: el selector puede atender (existe y no está
    /// colgado); si no, se deja todo a Windows. `misma_app`: Alt + la tecla de encima de Tab encendido.
    pub fn paso(&mut self, e: Ev, permitido: bool, misma_app: bool) -> (bool, Orden) {
        if e.inyectada { return (false, Orden::Nada); }
        if !e.abajo {
            // (Alt nunca está en `comer`: su soltar siempre pasa)
            if self.comer & e.tecla.bit() != 0 {
                self.comer &= !e.tecla.bit();
                return (true, Orden::Nada);
            }
            if e.tecla == Tecla::Alt && self.abierto {
                self.abierto = false;
                return (false, Orden::Elegir);
            }
            return (false, Orden::Nada);
        }
        if self.abierto && !e.alt && !matches!(e.tecla, Tecla::Alt | Tecla::Shift | Tecla::Mod) {
            // Se perdió el soltar de Alt (p. ej., Windows quitó el gancho un momento): se cierra y la tecla
            // pasa tal cual
            self.abierto = false;
            self.comer = 0;
            return (false, Orden::Cancelar);
        }
        if !self.abierto {
            if !permitido || !e.alt { return (false, Orden::Nada); }
            let misma = match e.tecla { Tecla::Tab => false, Tecla::Encima if misma_app => true, _ => return (false, Orden::Nada) };
            self.abierto = true;
            self.comer |= e.tecla.bit();
            return (true, Orden::Abrir { atras: e.shift, misma_app: misma });
        }
        let orden = match e.tecla {
            Tecla::Tab | Tecla::Encima => if e.shift { Orden::Anterior } else { Orden::Siguiente },
            Tecla::Izq | Tecla::Arriba => Orden::Anterior,
            Tecla::Der | Tecla::Abajo => Orden::Siguiente,
            Tecla::Intro => Orden::Elegir,
            Tecla::Esc => Orden::Cancelar,
            _ => Orden::Nada,
        };
        if orden != Orden::Nada {
            self.comer |= e.tecla.bit();
            if matches!(orden, Orden::Elegir | Orden::Cancelar) { self.abierto = false; }
            return (true, orden);
        }
        match e.tecla {
            // Cualquier otra (Alt+F4, una letra…): se cierra el selector y la tecla llega a la ventana de
            // siempre, como si no hubiera nada
            Tecla::Otra => { self.abierto = false; (false, Orden::Cancelar) }
            // Alt (que se repite al mantenerla), Mayús, Ctrl y Win: pasan sin más
            _ => (false, Orden::Nada),
        }
    }
}

// ---------------------------------------------------------------- ventanas
/// Una ventana para el selector: su manija, la clave de su app (`model::group_key`), título y si está
/// minimizada.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ventana { pub hwnd: isize, pub app: String, pub titulo: String, pub min: bool }

/// Las ventanas en el orden del selector: el de Windows (Z: la más reciente arriba), con la activa la
/// primera. `misma_app`: solo las de la app activa (o, si no hay activa en la lista, la de la primera).
/// Como mucho `max`.
pub(crate) fn ordenar(mut v: Vec<Ventana>, fg: isize, misma_app: bool, max: usize) -> Vec<Ventana> {
    if let Some(i) = v.iter().position(|w| w.hwnd == fg) {
        let w = v.remove(i);
        v.insert(0, w);
    }
    if misma_app {
        if let Some(app) = v.first().map(|w| w.app.clone()) { v.retain(|w| w.app == app); }
    }
    v.truncate(max);
    v
}

/// Cuál se elige al abrir: la anterior a la activa (la segunda), o la última hacia atrás. Si la activa
/// no está en la lista (el escritorio), la primera.
pub(crate) fn inicial(n: usize, activa_primera: bool, atras: bool) -> Option<usize> {
    match n {
        0 => None,
        1 => Some(0),
        _ if atras => Some(n - 1),
        _ => Some(if activa_primera { 1 } else { 0 }),
    }
}

/// Siguiente o anterior, dando la vuelta.
pub(crate) fn mover(i: usize, n: usize, adelante: bool) -> usize {
    if n == 0 { return 0; }
    if adelante { (i + 1) % n } else { (i + n - 1) % n }
}

// ---------------------------------------------------------------- disposición del panel
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Vista { Miniaturas, Iconos }

/// Margen del panel, hueco entre casillas y alto de la franja del título (DIP).
pub(crate) const PAD: f32 = 16.0;
pub(crate) const GAP: f32 = 8.0;
pub(crate) const TITULO_H: f32 = 38.0;
pub(crate) const RADIO: f32 = 26.0;
/// Casilla a tamaño completo (DIP): con miniatura y con icono grande.
const MINI: (f32, f32) = (216.0, 164.0);
const ICONO: (f32, f32) = (116.0, 116.0);
/// Hasta dónde encoge antes de pasar a varias filas.
pub(crate) const MIN_K: f32 = 0.62;
/// El panel ocupa como mucho esto de la pantalla.
const MAX_ANCHO: f32 = 0.92;
const MAX_ALTO: f32 = 0.86;
/// Ancho mínimo del panel (DIP): con una o dos ventanas, el título no se corta enseguida.
const MIN_ANCHO: f32 = 380.0;
/// Margen de dentro de la casilla y alto de la franja del icono bajo la miniatura (a tamaño completo).
const IN: f32 = 8.0;
const FRANJA: f32 = 34.0;

/// El panel: su tamaño (DIP), filas y columnas, la escala de las casillas, cuántas caben y el sitio de
/// cada una (relativo a la esquina del panel), y la caja del título.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Disp { pub w: f32, pub h: f32, pub cols: usize, pub filas: usize, pub k: f32, pub casillas: Vec<[f32; 4]>, pub titulo: [f32; 4] }

impl Disp { pub fn n(&self) -> usize { self.casillas.len() } }

/// Coloca `n` casillas en un panel que quepa en una pantalla de `ancho` × `alto` DIP: una fila a tamaño
/// completo si cabe; si no, la fila encoge hasta `MIN_K`; si ni así, varias filas (centrada la última) y,
/// si tampoco caben, solo las que quepan.
pub(crate) fn disponer(n: usize, vista: Vista, ancho: f32, alto: f32) -> Disp {
    let (tw, th) = match vista { Vista::Miniaturas => MINI, Vista::Iconos => ICONO };
    let max_w = (ancho * MAX_ANCHO).max(tw * MIN_K + 2.0 * PAD);
    let max_h = (alto * MAX_ALTO).max(th * MIN_K + 2.0 * PAD + TITULO_H);
    let n = n.max(1);
    let fila = |k: f32| 2.0 * PAD + n as f32 * tw * k + (n - 1) as f32 * GAP;
    let (k, cols) = if fila(1.0) <= max_w {
        (1.0, n)
    } else {
        let k = (max_w - 2.0 * PAD - (n - 1) as f32 * GAP) / (n as f32 * tw);
        if k >= MIN_K { (k, n) } else {
            let cols = (((max_w - 2.0 * PAD + GAP) / (tw * MIN_K + GAP)).floor() as usize).max(1);
            (MIN_K, cols)
        }
    };
    let (cw, ch) = (tw * k, th * k);
    let filas_max = (((max_h - 2.0 * PAD - TITULO_H + GAP) / (ch + GAP)).floor() as usize).max(1);
    let filas = n.div_ceil(cols).min(filas_max);
    let caben = n.min(cols * filas);
    // (con pocas casillas, un mínimo de ancho para que quepa el título)
    let w = (2.0 * PAD + cols as f32 * cw + (cols - 1) as f32 * GAP).max(MIN_ANCHO.min(max_w));
    let h = 2.0 * PAD + filas as f32 * ch + (filas - 1) as f32 * GAP + TITULO_H;
    let mut casillas = Vec::with_capacity(caben);
    for i in 0..caben {
        let (f, c) = (i / cols, i % cols);
        // La última fila, centrada si no está llena
        let en_fila = if f == filas - 1 { caben - f * cols } else { cols };
        let x0 = (w - (en_fila as f32 * cw + (en_fila - 1) as f32 * GAP)) / 2.0;
        let x = x0 + c as f32 * (cw + GAP);
        let y = PAD + f as f32 * (ch + GAP);
        casillas.push([x, y, x + cw, y + ch]);
    }
    let ty = h - PAD - TITULO_H;
    Disp { w, h, cols, filas, k, casillas, titulo: [PAD + 8.0, ty + 6.0, w - PAD - 8.0, h - PAD + 2.0] }
}

/// Dentro de una casilla: la caja de la imagen (la miniatura con la forma de su ventana, centrada en el
/// hueco de arriba; en vista de iconos, el icono grande) y la del icono de la app (en la franja de abajo;
/// en vista de iconos es la misma que la imagen).
pub(crate) fn interior(c: [f32; 4], vista: Vista, k: f32, aspecto: f32) -> ([f32; 4], [f32; 4]) {
    let (cx, w, h) = ((c[0] + c[2]) / 2.0, c[2] - c[0], c[3] - c[1]);
    match vista {
        Vista::Iconos => {
            let lado = (w.min(h) * 0.70).round();
            let r = [cx - lado / 2.0, (c[1] + c[3]) / 2.0 - lado / 2.0, cx + lado / 2.0, (c[1] + c[3]) / 2.0 + lado / 2.0];
            (r, r)
        }
        Vista::Miniaturas => {
            let (m, franja) = (IN * k, FRANJA * k);
            let (bw, bh) = (w - 2.0 * m, h - m - franja);
            let a = if aspecto.is_finite() && aspecto > 0.05 { aspecto } else { 1.6 };
            let (iw, ih) = if bw / bh > a { (bh * a, bh) } else { (bw, bw / a) };
            let top = c[1] + m + (bh - ih) / 2.0;
            let img = [cx - iw / 2.0, top, cx + iw / 2.0, top + ih];
            let lado = (22.0 * k).max(16.0);
            let iy = c[3] - franja / 2.0;
            (img, [cx - lado / 2.0, iy - lado / 2.0, cx + lado / 2.0, iy + lado / 2.0])
        }
    }
}

/// Casilla bajo un punto del panel (DIP relativos a su esquina).
pub(crate) fn casilla_en(d: &Disp, x: f32, y: f32) -> Option<usize> {
    d.casillas.iter().position(|c| x >= c[0] && x <= c[2] && y >= c[1] && y <= c[3])
}

/// Rectángulo del panel centrado en un área (píxeles de pantalla), con su tamaño en DIP y la escala.
pub(crate) fn centrar(area: (i32, i32, i32, i32), w: f32, h: f32, s: f32) -> (i32, i32, i32, i32) {
    let (pw, ph) = ((w * s).round() as i32, (h * s).round() as i32);
    let x = area.0 + ((area.2 - area.0) - pw) / 2;
    let y = area.1 + ((area.3 - area.1) - ph) / 2;
    (x, y, x + pw, y + ph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: Tecla, abajo: bool, alt: bool) -> Ev { Ev { tecla: t, abajo, alt, shift: false, inyectada: false } }
    fn evs(t: Tecla, abajo: bool, alt: bool) -> Ev { Ev { shift: true, ..ev(t, abajo, alt) } }

    #[test]
    fn reconoce_las_teclas() {
        assert_eq!(tecla(0x09, 0x0F), Tecla::Tab);
        assert_eq!(tecla(0xA4, 0x38), Tecla::Alt);
        assert_eq!(tecla(0xA5, 0x38), Tecla::Alt);
        assert_eq!(tecla(0x12, 0x38), Tecla::Alt);
        assert_eq!(tecla(0xA0, 0x2A), Tecla::Shift);
        assert_eq!(tecla(0xA2, 0x1D), Tecla::Mod);
        assert_eq!(tecla(0x5B, 0x5B), Tecla::Mod);
        // La tecla de encima de Tab por su sitio: º en español (VK_OEM_5), ` en inglés (VK_OEM_3)
        assert_eq!(tecla(0xDC, 0x29), Tecla::Encima);
        assert_eq!(tecla(0xC0, 0x29), Tecla::Encima);
        // La ñ (VK_OEM_3 en español, otro sitio) no lo es
        assert_eq!(tecla(0xC0, 0x27), Tecla::Otra);
        assert_eq!(tecla(0x1B, 1), Tecla::Esc);
        assert_eq!(tecla(0x0D, 0x1C), Tecla::Intro);
        assert_eq!(tecla(0x73, 0x3E), Tecla::Otra); // F4
    }

    #[test]
    fn orden_ida_y_vuelta() {
        for o in [Orden::Nada, Orden::Siguiente, Orden::Anterior, Orden::Elegir, Orden::Cancelar,
                  Orden::Abrir { atras: false, misma_app: false }, Orden::Abrir { atras: true, misma_app: false },
                  Orden::Abrir { atras: false, misma_app: true }, Orden::Abrir { atras: true, misma_app: true }] {
            assert_eq!(Orden::de_codigo(o.codigo()), o);
        }
    }

    #[test]
    fn sin_alt_no_se_traga_nada() {
        let mut m = Teclas::default();
        for t in [Tecla::Tab, Tecla::Esc, Tecla::Intro, Tecla::Izq, Tecla::Encima, Tecla::Otra, Tecla::Shift] {
            assert_eq!(m.paso(ev(t, true, false), true, true), (false, Orden::Nada));
            assert_eq!(m.paso(ev(t, false, false), true, true), (false, Orden::Nada));
        }
        assert!(!m.abierto());
    }

    #[test]
    fn alt_tab_completo() {
        let mut m = Teclas::default();
        // Alt abajo: pasa
        assert_eq!(m.paso(ev(Tecla::Alt, true, true), true, true), (false, Orden::Nada));
        // Tab: se lo traga y abre
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), true, true), (true, Orden::Abrir { atras: false, misma_app: false }));
        assert!(m.abierto());
        // Su soltar también
        assert_eq!(m.paso(ev(Tecla::Tab, false, true), true, true), (true, Orden::Nada));
        // Otro Tab: siguiente; con Mayús, anterior
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), true, true), (true, Orden::Siguiente));
        assert_eq!(m.paso(ev(Tecla::Tab, false, true), true, true), (true, Orden::Nada));
        assert_eq!(m.paso(evs(Tecla::Shift, true, true), true, true), (false, Orden::Nada));
        assert_eq!(m.paso(evs(Tecla::Tab, true, true), true, true), (true, Orden::Anterior));
        assert_eq!(m.paso(evs(Tecla::Tab, false, true), true, true), (true, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Shift, false, true), true, true), (false, Orden::Nada));
        // Alt se repite mientras se mantiene: pasa sin más
        assert_eq!(m.paso(ev(Tecla::Alt, true, true), true, true), (false, Orden::Nada));
        // Soltar Alt: pasa (Windows tiene que verlo) y elige
        assert_eq!(m.paso(ev(Tecla::Alt, false, false), true, true), (false, Orden::Elegir));
        assert!(!m.abierto());
        // Ya cerrado: un Tab sin Alt es un Tab normal
        assert_eq!(m.paso(ev(Tecla::Tab, true, false), true, true), (false, Orden::Nada));
    }

    #[test]
    fn mayus_al_abrir_va_hacia_atras() {
        let mut m = Teclas::default();
        assert_eq!(m.paso(evs(Tecla::Tab, true, true), true, true), (true, Orden::Abrir { atras: true, misma_app: false }));
    }

    #[test]
    fn esc_cancela_y_tab_vuelve_a_abrir() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        assert_eq!(m.paso(ev(Tecla::Esc, true, true), true, true), (true, Orden::Cancelar));
        assert!(!m.abierto());
        // El soltar de Esc también se lo come (se tragó su pulsación)
        assert_eq!(m.paso(ev(Tecla::Esc, false, true), true, true), (true, Orden::Nada));
        // Con Alt aún pulsada, otro Tab abre de nuevo
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), true, true).1, Orden::Abrir { atras: false, misma_app: false });
        // Soltar Alt: elige
        assert_eq!(m.paso(ev(Tecla::Alt, false, false), true, true), (false, Orden::Elegir));
        // Un Esc suelto, después, no es nuestro
        assert_eq!(m.paso(ev(Tecla::Esc, true, false), true, true), (false, Orden::Nada));
    }

    #[test]
    fn flechas_e_intro() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        assert_eq!(m.paso(ev(Tecla::Der, true, true), true, true), (true, Orden::Siguiente));
        assert_eq!(m.paso(ev(Tecla::Abajo, true, true), true, true), (true, Orden::Siguiente));
        assert_eq!(m.paso(ev(Tecla::Izq, true, true), true, true), (true, Orden::Anterior));
        assert_eq!(m.paso(ev(Tecla::Arriba, true, true), true, true), (true, Orden::Anterior));
        assert_eq!(m.paso(ev(Tecla::Intro, true, true), true, true), (true, Orden::Elegir));
        assert!(!m.abierto());
        assert_eq!(m.paso(ev(Tecla::Intro, false, true), true, true), (true, Orden::Nada));
        // Soltar Alt ya no elige otra vez
        assert_eq!(m.paso(ev(Tecla::Alt, false, false), true, true), (false, Orden::Nada));
    }

    #[test]
    fn otra_tecla_cierra_y_pasa() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        // Alt+F4 con el selector abierto: se cierra y F4 llega a la ventana
        assert_eq!(m.paso(ev(Tecla::Otra, true, true), true, true), (false, Orden::Cancelar));
        assert!(!m.abierto());
        assert_eq!(m.paso(ev(Tecla::Otra, false, true), true, true), (false, Orden::Nada));
        // Ctrl y Win no lo cierran
        m.paso(ev(Tecla::Tab, true, true), true, true);
        assert_eq!(m.paso(ev(Tecla::Mod, true, true), true, true), (false, Orden::Nada));
        assert!(m.abierto());
    }

    #[test]
    fn sin_permiso_todo_a_windows() {
        let mut m = Teclas::default();
        // Selector colgado o sin ventana: Alt+Tab llega a Windows
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), false, true), (false, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Tab, false, true), false, true), (false, Orden::Nada));
        assert!(!m.abierto());
    }

    #[test]
    fn misma_app_solo_si_esta_encendida() {
        let mut m = Teclas::default();
        assert_eq!(m.paso(ev(Tecla::Encima, true, true), true, false), (false, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Encima, true, true), true, true), (true, Orden::Abrir { atras: false, misma_app: true }));
        assert_eq!(m.paso(ev(Tecla::Encima, false, true), true, true), (true, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Encima, true, true), true, true), (true, Orden::Siguiente));
    }

    #[test]
    fn las_inyectadas_no_se_tocan() {
        let mut m = Teclas::default();
        let mut e = ev(Tecla::Tab, true, true);
        e.inyectada = true;
        assert_eq!(m.paso(e, true, true), (false, Orden::Nada));
        assert!(!m.abierto());
        m.paso(ev(Tecla::Tab, true, true), true, true);
        // Abierto: la tecla de máscara que inyectamos (u otra inyectada) no lo cierra
        let mut o = ev(Tecla::Otra, true, true);
        o.inyectada = true;
        assert_eq!(m.paso(o, true, true), (false, Orden::Nada));
        assert!(m.abierto());
    }

    #[test]
    fn se_recupera_si_se_pierde_el_soltar_de_alt() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        // Llega un Tab sin Alt: el soltar se perdió. Se cierra y el Tab pasa
        assert_eq!(m.paso(ev(Tecla::Tab, true, false), true, true), (false, Orden::Cancelar));
        assert!(!m.abierto());
        // Y su soltar ya no se come (no queda nada pendiente)
        assert_eq!(m.paso(ev(Tecla::Tab, false, false), true, true), (false, Orden::Nada));
    }

    fn v(h: isize, app: &str) -> Ventana { Ventana { hwnd: h, app: app.into(), titulo: format!("v{h}"), min: false } }

    #[test]
    fn orden_de_las_ventanas() {
        let z = vec![v(1, "a"), v(2, "b"), v(3, "a"), v(4, "c")];
        // La activa ya arriba: igual
        assert_eq!(ordenar(z.clone(), 1, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        // La activa más abajo en Z (p. ej. una siempre encima por delante): pasa la primera
        assert_eq!(ordenar(z.clone(), 3, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![3, 1, 2, 4]);
        // Sin activa en la lista: el orden Z tal cual
        assert_eq!(ordenar(z.clone(), 99, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        // Misma app: solo las de la activa
        assert_eq!(ordenar(z.clone(), 3, true, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![3, 1]);
        assert_eq!(ordenar(z.clone(), 99, true, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 3]);
        // Tope
        assert_eq!(ordenar(z.clone(), 1, false, 2).len(), 2);
        assert!(ordenar(Vec::new(), 1, true, 5).is_empty());
    }

    #[test]
    fn eleccion_inicial_y_movimiento() {
        assert_eq!(inicial(0, true, false), None);
        assert_eq!(inicial(1, true, false), Some(0));
        assert_eq!(inicial(1, true, true), Some(0));
        assert_eq!(inicial(5, true, false), Some(1));
        assert_eq!(inicial(5, false, false), Some(0));
        assert_eq!(inicial(5, true, true), Some(4));
        assert_eq!(mover(4, 5, true), 0);
        assert_eq!(mover(0, 5, false), 4);
        assert_eq!(mover(2, 5, true), 3);
        assert_eq!(mover(0, 0, true), 0);
    }

    #[test]
    fn una_fila_a_tamano_completo_si_cabe() {
        let d = disponer(4, Vista::Miniaturas, 1920.0, 1080.0);
        assert_eq!((d.cols, d.filas, d.k, d.n()), (4, 1, 1.0, 4));
        assert!((d.w - (2.0 * PAD + 4.0 * MINI.0 + 3.0 * GAP)).abs() < 1e-3);
        assert!((d.h - (2.0 * PAD + MINI.1 + TITULO_H)).abs() < 1e-3);
        // Casillas en orden, sin pisarse, dentro del panel
        for w in d.casillas.windows(2) { assert!(w[0][2] + GAP - 1e-3 <= w[1][0]); }
        assert!(d.casillas[0][0] >= PAD - 1e-3 && d.casillas[3][2] <= d.w - PAD + 1e-3);
        // Una sola: centrada
        let u = disponer(1, Vista::Iconos, 1920.0, 1080.0);
        assert_eq!(u.n(), 1);
        // (con un ancho mínimo para el título)
        assert!((u.w - MIN_ANCHO).abs() < 1e-3);
        assert!(((u.casillas[0][0] + u.casillas[0][2]) / 2.0 - u.w / 2.0).abs() < 1e-3);
        // Cero se trata como una (el panel nunca se pinta vacío, pero no se rompe)
        assert_eq!(disponer(0, Vista::Iconos, 1920.0, 1080.0).n(), 1);
    }

    #[test]
    fn encoge_antes_de_partir_en_filas() {
        // 8 miniaturas en 1280 DIP: no caben enteras pero sí encogidas
        let d = disponer(8, Vista::Miniaturas, 1280.0, 800.0);
        assert_eq!(d.filas, 1);
        assert!(d.k < 1.0 && d.k >= MIN_K);
        assert!(d.w <= 1280.0 * MAX_ANCHO + 1e-3);
    }

    #[test]
    fn muchas_en_varias_filas_con_la_ultima_centrada() {
        let d = disponer(20, Vista::Miniaturas, 1280.0, 800.0);
        assert!(d.filas > 1);
        assert_eq!(d.k, MIN_K);
        assert!(d.w <= 1280.0 * MAX_ANCHO + 1e-3 && d.h <= 800.0 * MAX_ALTO + 1e-3);
        let n = d.n();
        assert!(n <= 20 && n == 20.min(d.cols * d.filas));
        // La última fila (si no está llena) va centrada
        let ult = &d.casillas[(d.filas - 1) * d.cols..];
        let (l, r) = (ult[0][0], ult[ult.len() - 1][2]);
        assert!(((l + r) / 2.0 - d.w / 2.0).abs() < 1e-3);
        // Nunca se pisan
        for (i, a) in d.casillas.iter().enumerate() {
            for b in &d.casillas[i + 1..] { assert!(a[2] <= b[0] + 1e-3 || b[2] <= a[0] + 1e-3 || a[3] <= b[1] + 1e-3 || b[3] <= a[1] + 1e-3); }
        }
    }

    #[test]
    fn si_no_caben_solo_las_que_quepan() {
        // Pantalla pequeña y cien ventanas: las filas que quepan en alto
        let d = disponer(100, Vista::Miniaturas, 1024.0, 600.0);
        assert!(d.n() < 100);
        assert!(d.h <= 600.0 * MAX_ALTO + 1e-3);
        assert_eq!(d.n(), d.cols * d.filas);
        // Pantalla absurdamente estrecha: al menos una casilla
        let e = disponer(5, Vista::Iconos, 50.0, 50.0);
        assert!(e.n() >= 1 && e.cols >= 1 && e.filas >= 1);
    }

    #[test]
    fn iconos_mas_pequenos_que_miniaturas() {
        let a = disponer(6, Vista::Iconos, 1920.0, 1080.0);
        let b = disponer(6, Vista::Miniaturas, 1920.0, 1080.0);
        assert!(a.w < b.w && a.h < b.h);
    }

    #[test]
    fn interior_de_una_casilla() {
        let c = [10.0, 20.0, 10.0 + MINI.0, 20.0 + MINI.1];
        // Ventana apaisada: la imagen llena el ancho y queda centrada; el icono, debajo y centrado
        let (img, ic) = interior(c, Vista::Miniaturas, 1.0, 2.5);
        assert!((img[2] - img[0] - (MINI.0 - 2.0 * IN)).abs() < 1e-3);
        assert!(((img[2] - img[0]) / (img[3] - img[1]) - 2.5).abs() < 1e-3);
        assert!(img[3] <= ic[1] && ic[3] <= c[3]);
        assert!(((ic[0] + ic[2]) / 2.0 - (c[0] + c[2]) / 2.0).abs() < 1e-3);
        // Ventana alta: llena el alto
        let (img2, _) = interior(c, Vista::Miniaturas, 1.0, 0.5);
        assert!((img2[3] - img2[1] - (MINI.1 - IN - FRANJA)).abs() < 1e-3);
        assert!(img2[0] >= c[0] && img2[2] <= c[2]);
        // Aspecto raro: no se rompe
        let (img3, _) = interior(c, Vista::Miniaturas, 1.0, f32::NAN);
        assert!(img3.iter().all(|v| v.is_finite()));
        // Iconos: cuadrado centrado
        let (a, b) = interior([0.0, 0.0, 100.0, 100.0], Vista::Iconos, 1.0, 1.0);
        assert_eq!(a, b);
        assert!((a[2] - a[0] - (a[3] - a[1])).abs() < 1e-3 && ((a[0] + a[2]) / 2.0 - 50.0).abs() < 1e-3);
    }

    #[test]
    fn casilla_bajo_el_raton_y_centrado() {
        let d = disponer(3, Vista::Iconos, 1920.0, 1080.0);
        let c = d.casillas[1];
        assert_eq!(casilla_en(&d, (c[0] + c[2]) / 2.0, (c[1] + c[3]) / 2.0), Some(1));
        assert_eq!(casilla_en(&d, 1.0, 1.0), None);
        assert_eq!(centrar((0, 0, 1920, 1080), 400.0, 200.0, 1.5), (660, 390, 1260, 690));
        assert_eq!(centrar((-1920, 0, 0, 1080), 400.0, 200.0, 1.0), (-1160, 440, -760, 640));
    }
}
