//! Varios temporizadores con nombre, cronómetro con vueltas y alarmas a una hora fija.
//!
//! - El temporizador de la isla puede llevar nombre («temporizador 10 pasta»). Si ya hay uno en marcha, el
//!   nuevo espera en segundo plano y avisa al acabar; cuando la isla queda libre, sube el que antes acabe.
//! - Cronómetro: cuenta hacia arriba en la isla; un clic en ella marca una vuelta y la × lo para.
//! - Alarmas en `%APPDATA%\glassbar\alarmas.txt`, una por línea: `HH:MM|días|nombre` (días: 0 = una vez,
//!   1 = cada día, 2 = entre semana, 3 = fin de semana). Las de una vez se borran al sonar.

use crate::{i18n, live, sys};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Texto del último aviso de la isla (`Hud::Reloj`).
pub static AVISO: Mutex<String> = Mutex::new(String::new());

fn avisar(txt: String, crono: bool, sonar: bool) {
    *AVISO.lock().unwrap() = txt;
    live::show(live::Hud::Reloj(crono as u8), if sonar { 8000 } else { 2600 });
    if sonar { unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK); } }
}

// ---------------------------------------------------------------- temporizadores con nombre
/// Nombre del temporizador de la isla (vacío = sin nombre). `live::timer_start` lo borra.
pub static NOMBRE: Mutex<String> = Mutex::new(String::new());
/// Los que esperan en segundo plano: (nombre, fin, duración total).
static OTROS: Mutex<Vec<(String, Instant, u32)>> = Mutex::new(Vec::new());

/// Empieza un temporizador con nombre: en la isla si está libre, si no en segundo plano.
pub fn temporizador(nombre: &str, secs: u32) {
    if live::timer_left().is_none() {
        live::timer_start(secs);
        *NOMBRE.lock().unwrap() = nombre.to_string();
    } else {
        OTROS.lock().unwrap().push((nombre.to_string(), Instant::now() + Duration::from_secs(secs as u64), secs));
        let n = if nombre.is_empty() { i18n::t("Temporizador").to_string() } else { nombre.to_string() };
        avisar(i18n::tf("{} de {}: en espera", &[&n, &live::mmss(secs)]), false, false);
    }
}

/// Cuántos esperan en segundo plano.
pub fn en_espera() -> usize { OTROS.lock().unwrap().len() }

/// Etiqueta del temporizador de la isla: su nombre (o «Temporizador»), y «+N» si hay más esperando.
pub fn etiqueta() -> String {
    let n = NOMBRE.lock().unwrap().clone();
    let base = if n.is_empty() { i18n::t("Temporizador").to_string() } else { n };
    match en_espera() { 0 => base, k => format!("{base} +{k}") }
}

/// «temporizador 10 pasta», «5 min té», «timer 90s eggs» → (segundos, nombre). Sin nombre, None
/// (de eso ya se encarga `search_extra::timer_secs`).
pub fn con_nombre(q: &str) -> Option<(u32, String)> {
    let w: Vec<&str> = q.split_whitespace().collect();
    (1..w.len()).rev().find_map(|k| crate::search_extra::timer_secs(&w[..k].join(" ")).map(|s| (s, w[k..].join(" "))))
}

// ---------------------------------------------------------------- cronómetro
struct Crono { inicio: Instant, vueltas: Vec<Instant> }
static CRONO: Mutex<Option<Crono>> = Mutex::new(None);

/// Segundos que lleva el cronómetro y cuántas vueltas se han marcado.
pub fn crono() -> Option<(u32, usize)> {
    CRONO.lock().unwrap().as_ref().map(|c| (c.inicio.elapsed().as_secs() as u32, c.vueltas.len()))
}

pub fn crono_empezar() {
    *CRONO.lock().unwrap() = Some(Crono { inicio: Instant::now(), vueltas: Vec::new() });
    crate::repaint_bar();
}

/// Marca una vuelta: avisa de lo que ha durado esta y del total.
pub fn crono_vuelta() {
    let txt = {
        let mut g = CRONO.lock().unwrap();
        let Some(c) = g.as_mut() else { return };
        let ahora = Instant::now();
        let desde = c.vueltas.last().copied().unwrap_or(c.inicio);
        c.vueltas.push(ahora);
        i18n::tf("Vuelta {}: {} · total {}", &[&c.vueltas.len(), &live::mmss((ahora - desde).as_secs() as u32), &live::mmss((ahora - c.inicio).as_secs() as u32)])
    };
    avisar(txt, true, false);
}

/// Lo para y deja el total a la vista.
pub fn crono_parar() {
    let Some(c) = CRONO.lock().unwrap().take() else { return };
    let total = live::mmss(c.inicio.elapsed().as_secs() as u32);
    let txt = if c.vueltas.is_empty() { i18n::tf("Cronómetro: {}", &[&total]) } else { i18n::tf("Cronómetro: {} en {} vueltas", &[&total, &(c.vueltas.len() + 1)]) };
    avisar(txt, true, false);
}

// ---------------------------------------------------------------- alarmas
#[derive(Clone, Debug, PartialEq)]
pub struct Alarma { pub h: u8, pub m: u8, pub dias: u8, pub nombre: String }

impl Alarma {
    pub(crate) fn linea(&self) -> String { format!("{:02}:{:02}|{}|{}", self.h, self.m, self.dias, self.nombre) }
    pub(crate) fn de_linea(l: &str) -> Option<Alarma> {
        let mut p = l.splitn(3, '|');
        let (h, m) = hora(p.next()?)?;
        let dias = p.next()?.trim().parse().ok().filter(|d: &u8| *d <= 3)?;
        Some(Alarma { h, m, dias, nombre: p.next().unwrap_or("").trim().to_string() })
    }
    /// «07:30 · cada día · Levantarse»
    pub fn texto(&self) -> String {
        let d = match self.dias { 1 => i18n::t("cada día"), 2 => i18n::t("entre semana"), 3 => i18n::t("fin de semana"), _ => i18n::t("una vez") };
        let mut s = format!("{:02}:{:02} · {d}", self.h, self.m);
        if !self.nombre.is_empty() { s += " · "; s += &self.nombre; }
        s
    }
    /// ¿Suena este día de la semana? (0 = domingo)
    fn toca(&self, dia_semana: u16) -> bool {
        match self.dias { 2 => (1..=5).contains(&dia_semana), 3 => dia_semana == 0 || dia_semana == 6, _ => true }
    }
}

/// «7:30», «07:30», «7.30», «19h» → (hora, minuto).
fn hora(s: &str) -> Option<(u8, u8)> {
    let s = s.trim().trim_end_matches('h');
    let (h, m) = s.split_once([':', '.']).unwrap_or((s, "0"));
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// «alarma 7:30», «alarma 7:30 cada día Levantarse», «alarm 6:45 weekdays gym».
pub fn alarma_de(q: &str) -> Option<Alarma> {
    let q = q.trim();
    let l = q.to_lowercase();
    let resto = ["alarma ", "alarm ", "despertador "].iter().find_map(|k| l.strip_prefix(k).map(|_| &q[k.len()..]))?.trim();
    let (t, mut resto) = resto.split_once(' ').unwrap_or((resto, ""));
    let (h, m) = hora(t)?;
    // Sin dos puntos solo vale «19h» (un número suelto sería un temporizador: «alarma 10» = 10 min)
    if !t.contains([':', '.']) && !t.ends_with('h') { return None; }
    let mut dias = 0;
    let rl = resto.to_lowercase();
    for (k, d) in [("cada día", 1), ("cada dia", 1), ("todos los días", 1), ("todos los dias", 1), ("every day", 1), ("daily", 1), ("entre semana", 2), ("laborables", 2), ("weekdays", 2), ("fin de semana", 3), ("weekend", 3), ("weekends", 3)] {
        if rl.starts_with(k) { dias = d; resto = resto[k.len()..].trim(); break; }
    }
    Some(Alarma { h, m, dias, nombre: resto.trim().to_string() })
}

fn archivo() -> String { sys::config_dir() + "\\alarmas.txt" }

pub fn alarmas() -> Vec<Alarma> {
    std::fs::read_to_string(archivo()).unwrap_or_default().lines().filter_map(Alarma::de_linea).collect()
}

fn guardar(v: &[Alarma]) {
    let txt: String = v.iter().map(|a| a.linea() + "\n").collect();
    if v.is_empty() { let _ = std::fs::remove_file(archivo()); } else { let _ = std::fs::write(archivo(), txt); }
}

pub fn poner(a: Alarma) {
    let mut v = alarmas();
    v.retain(|x| !(x.h == a.h && x.m == a.m));
    let txt = a.texto();
    v.push(a);
    v.sort_by_key(|x| (x.h, x.m));
    guardar(&v);
    avisar(i18n::tf("Alarma: {}", &[&txt]), false, false);
}

pub fn quitar(i: usize) {
    let mut v = alarmas();
    if i < v.len() { v.remove(i); guardar(&v); }
}

// ---------------------------------------------------------------- el reloj que lo mira todo
/// Cada segundo: temporizadores en espera y alarmas.
pub fn empezar() {
    std::thread::spawn(|| {
        let mut ultimo_min = (99u8, 99u8);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let ahora = Instant::now();
            // Los de segundo plano que acaban
            let hechos: Vec<String> = {
                let mut o = OTROS.lock().unwrap();
                let (fuera, quedan): (Vec<_>, Vec<_>) = o.drain(..).partition(|x| x.1 <= ahora);
                *o = quedan;
                fuera.into_iter().map(|x| x.0).collect()
            };
            for n in hechos {
                let n = if n.is_empty() { i18n::t("Temporizador").to_string() } else { n };
                avisar(i18n::tf("{}: se acabó el tiempo", &[&n]), false, true);
            }
            // Isla libre (y el aviso del anterior ya visto): sube el que antes acabe
            let libre = live::timer_left().is_none() && (*live::LAST_DONE.lock().unwrap()).is_none_or(|d| d.1.elapsed().as_secs() >= 8);
            if libre {
                let sig = {
                    let mut o = OTROS.lock().unwrap();
                    let i = o.iter().enumerate().min_by_key(|(_, x)| x.1).map(|(i, _)| i);
                    i.map(|i| o.remove(i))
                };
                if let Some((n, fin, _)) = sig {
                    let left = fin.saturating_duration_since(ahora).as_secs().max(1) as u32;
                    live::timer_start(left);
                    *NOMBRE.lock().unwrap() = n;
                }
            }
            // Alarmas: una vez por minuto, al cambiar de minuto
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let min = (t.wHour as u8, t.wMinute as u8);
            if min == ultimo_min { continue; }
            ultimo_min = min;
            let v = alarmas();
            let suenan: Vec<usize> = v.iter().enumerate().filter(|(_, a)| (a.h, a.m) == min && a.toca(t.wDayOfWeek)).map(|(i, _)| i).collect();
            for &i in &suenan {
                let a = &v[i];
                let n = if a.nombre.is_empty() { i18n::t("Alarma").to_string() } else { a.nombre.clone() };
                avisar(format!("{n} · {:02}:{:02}", a.h, a.m), false, true);
            }
            if suenan.iter().any(|&i| v[i].dias == 0) {
                let quedan: Vec<Alarma> = v.iter().enumerate().filter(|(i, a)| !(suenan.contains(i) && a.dias == 0)).map(|(_, a)| a.clone()).collect();
                guardar(&quedan);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporizador_con_nombre() {
        assert_eq!(con_nombre("temporizador 10 pasta"), Some((600, "pasta".into())));
        assert_eq!(con_nombre("5 min té verde"), Some((300, "té verde".into())));
        assert_eq!(con_nombre("timer 1h 30m horno"), Some((5400, "horno".into())));
        assert_eq!(con_nombre("temporizador 10"), None);
        assert_eq!(con_nombre("hola que tal"), None);
    }

    #[test]
    fn alarmas_desde_el_buscador() {
        assert_eq!(alarma_de("alarma 7:30"), Some(Alarma { h: 7, m: 30, dias: 0, nombre: String::new() }));
        assert_eq!(alarma_de("Alarma 07:30 cada día Levantarse"), Some(Alarma { h: 7, m: 30, dias: 1, nombre: "Levantarse".into() }));
        assert_eq!(alarma_de("alarm 6.45 weekdays gym"), Some(Alarma { h: 6, m: 45, dias: 2, nombre: "gym".into() }));
        assert_eq!(alarma_de("alarma 19h fin de semana"), Some(Alarma { h: 19, m: 0, dias: 3, nombre: String::new() }));
        // Un número suelto sigue siendo un temporizador de minutos
        assert_eq!(alarma_de("alarma 10"), None);
        assert_eq!(alarma_de("alarma 25:00"), None);
    }

    #[test]
    fn linea_de_ida_y_vuelta() {
        let a = Alarma { h: 9, m: 5, dias: 2, nombre: "Reunión | diaria".into() };
        assert_eq!(Alarma::de_linea(&a.linea()), Some(a.clone()));
        assert!(a.toca(1) && !a.toca(0));
        assert!(Alarma { dias: 3, ..a.clone() }.toca(6));
    }
}

// ---------------------------------------------------------------- estadísticas del pomodoro
/// Cada bloque de concentración terminado es una línea con su fecha (`2026-12-13`) en `pomodoro.txt`.
fn archivo_pomo() -> String { sys::config_dir() + "\\pomodoro.txt" }

/// Días desde el 1-1-1970 de una fecha (calendario civil).
pub fn dias(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn hoy() -> (i32, u32, u32, usize) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear as i32, t.wMonth as u32, t.wDay as u32, t.wDayOfWeek as usize)
}

/// Apunta un bloque terminado hoy.
pub fn pomo_anotar() {
    use std::io::Write;
    let (y, m, d, _) = hoy();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(archivo_pomo()) { let _ = writeln!(f, "{y:04}-{m:02}-{d:02}"); }
}

fn fechas(texto: &str) -> Vec<i64> {
    texto.lines().filter_map(|l| {
        let mut p = l.trim().split('-');
        Some(dias(p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?))
    }).collect()
}

/// Bloques de cada día de la semana de `hoy` (lunes a domingo); `dsem` es el día de la semana (0 = domingo).
pub fn semana(texto: &str, hoy: i64, dsem: usize) -> [u32; 7] {
    let lunes = hoy - ((dsem + 6) % 7) as i64;
    let mut s = [0u32; 7];
    for f in fechas(texto) { if (lunes..lunes + 7).contains(&f) { s[(f - lunes) as usize] += 1; } }
    s
}

/// CSV con una fila por día: fecha, bloques y minutos de concentración.
pub fn csv(texto: &str) -> String {
    let mut por_dia: std::collections::BTreeMap<String, u32> = Default::default();
    for l in texto.lines().map(str::trim).filter(|l| l.len() == 10) { *por_dia.entry(l.to_string()).or_default() += 1; }
    let mut s = String::from("date,blocks,minutes\n");
    for (d, n) in por_dia { s += &format!("{d},{n},{}\n", n * crate::live::POMO_FOCUS); }
    s
}

/// Para el buscador: (título, días de la semana, CSV para copiar).
pub fn pomo_resumen() -> (String, String, String) {
    let texto = if sys::demo() { "2026-12-07\n2026-12-07\n2026-12-08\n2026-12-08\n2026-12-08\n2026-12-10\n2026-12-11\n2026-12-11\n".to_string() } else { std::fs::read_to_string(archivo_pomo()).unwrap_or_default() };
    let (y, m, d, w) = hoy();
    let s = semana(&texto, dias(y, m, d), w);
    let n: u32 = s.iter().sum();
    let titulo = crate::i18n::tf("Esta semana: {} bloques · {}", &[&n, &crate::live::hm(n * crate::live::POMO_FOCUS)]);
    let dias_txt = (0..7).map(|i| format!("{} {}", crate::i18n::weekday_short((i + 1) % 7), s[i])).collect::<Vec<_>>().join(" · ");
    (titulo, dias_txt, csv(&texto))
}

#[cfg(test)]
mod pomo_tests {
    use super::*;

    #[test]
    fn semana_y_csv() {
        assert_eq!(dias(1970, 1, 1), 0);
        assert_eq!(dias(2026, 12, 13) - dias(2026, 12, 7), 6);
        let t = "2026-12-07\n2026-12-07\n2026-12-13\n2026-12-06\n2026-12-14\n";
        // Domingo 13: la semana va del lunes 7 al domingo 13
        assert_eq!(semana(t, dias(2026, 12, 13), 0), [2, 0, 0, 0, 0, 0, 1]);
        // Lunes 14: semana nueva
        assert_eq!(semana(t, dias(2026, 12, 14), 1), [1, 0, 0, 0, 0, 0, 0]);
        assert!(csv(t).contains("2026-12-07,2,50\n"));
    }
}
