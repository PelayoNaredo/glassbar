//! Limpieza desde el buscador: temporales viejos (se borran; lo que esté en uso se queda) y descargas de hace
//! más de 90 días (a la Papelera, se pueden recuperar). Las apps que arrancan con Windows van a su página de
//! Configuración.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Entradas de primer nivel de `dir` sin tocar desde hace más de `dias` (por fecha de modificación).
pub fn viejos(dir: &Path, dias: u64, ahora: SystemTime) -> Vec<PathBuf> {
    let limite = ahora.checked_sub(Duration::from_secs(dias * 86_400)).unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten().filter(|e| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < limite)).map(|e| e.path()).collect()
}

/// Bytes de un archivo o carpeta (recorrido completo; sin seguir enlaces).
pub fn tamano(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if m.is_file() { return m.len(); }
    if !m.is_dir() { return 0; }
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| tamano(&e.path())).sum()).unwrap_or(0)
}

/// Borra lo de más de un día en `dir`; devuelve los bytes liberados (lo que esté en uso falla y se queda).
pub fn limpiar_en(dir: &Path) -> u64 {
    let mut libres = 0;
    for p in viejos(dir, 1, SystemTime::now()) {
        let t = tamano(&p);
        let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
        // Una carpeta a medias también libera: se mide lo que queda
        libres += if ok { t } else { t.saturating_sub(tamano(&p)) };
    }
    libres
}

pub fn mb(b: u64) -> String { if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{} MB", b >> 20) } }

/// «limpiar temporales»: en un hilo, con aviso en la isla al acabar.
pub fn temporales() {
    std::thread::spawn(|| {
        let b = limpiar_en(&std::env::temp_dir());
        crate::live::nota("\u{E74D}", &crate::i18n::tf("Temporales: {} liberados", &[&mb(b)]));
    });
}

/// «descargas viejas»: lo de más de 90 días de Descargas, a la Papelera.
pub fn descargas() {
    use windows::Win32::UI::Shell::FOLDERID_Downloads;
    let Some(d) = crate::live::known_folder(&FOLDERID_Downloads) else { return };
    let v: Vec<String> = viejos(Path::new(&d), 90, SystemTime::now()).into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
    if v.is_empty() { crate::live::nota("\u{E896}", crate::i18n::t("No hay descargas de hace más de 90 días")); return; }
    crate::dock::a_papelera(v);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    #[test]
    fn solo_lo_viejo() {
        let d = std::env::temp_dir().join(format!("gb_limpieza_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.tmp"), vec![0u8; 3000]).unwrap();
        std::fs::write(d.join("sub").join("b.tmp"), vec![0u8; 2000]).unwrap();
        assert_eq!(super::tamano(&d), 5000);
        // Hoy nada es viejo; dentro de dos días, todo
        assert!(super::viejos(&d, 1, SystemTime::now()).is_empty());
        let mut v = super::viejos(&d, 1, SystemTime::now() + Duration::from_secs(2 * 86_400));
        v.sort();
        assert_eq!(v.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(super::mb(5 << 20), "5 MB");
        assert_eq!(super::mb(3 << 29), "1.5 GB");
    }
}
