//! Cleanup from the search box: old temp files (deleted; anything in use stays) and downloads older than
//! 90 days (sent to the Recycle Bin).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Top-level entries of `dir` not modified in more than `days` days.
pub fn old_files(dir: &Path, days: u64, now: SystemTime) -> Vec<PathBuf> {
    let cutoff = now.checked_sub(Duration::from_secs(days * 86_400)).unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten().filter(|e| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff)).map(|e| e.path()).collect()
}

/// Size in bytes of a file or folder (recursive; does not follow links).
pub fn dir_size(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if m.is_file() { return m.len(); }
    if !m.is_dir() { return 0; }
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| dir_size(&e.path())).sum()).unwrap_or(0)
}

/// Deletes entries older than a day in `dir`; returns bytes freed (files in use fail and stay).
pub fn clean_in(dir: &Path) -> u64 {
    let mut freed = 0;
    for p in old_files(dir, 1, SystemTime::now()) {
        let size = dir_size(&p);
        let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
        // A partially deleted folder still frees space: measure what is left
        freed += if ok { size } else { size.saturating_sub(dir_size(&p)) };
    }
    freed
}

pub fn mb(b: u64) -> String { if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{} MB", b >> 20) } }

/// "limpiar temporales": runs on a thread and notifies on the island when done.
pub fn temp_files() {
    std::thread::spawn(|| {
        let b = clean_in(&std::env::temp_dir());
        crate::live::note("\u{E74D}", &crate::i18n::tf("Temporales: {} liberados", &[&mb(b)]));
    });
}

/// "descargas viejas": Downloads entries older than 90 days go to the Recycle Bin.
pub fn downloads() {
    use windows::Win32::UI::Shell::FOLDERID_Downloads;
    let Some(dir) = crate::live::known_folder(&FOLDERID_Downloads) else { return };
    let old: Vec<String> = old_files(Path::new(&dir), 90, SystemTime::now()).into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
    if old.is_empty() { crate::live::note("\u{E896}", crate::i18n::t("No hay descargas de hace más de 90 días")); return; }
    crate::dock::to_recycle_bin(old);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    #[test]
    fn only_old_entries() {
        let d = std::env::temp_dir().join(format!("gb_limpieza_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.tmp"), vec![0u8; 3000]).unwrap();
        std::fs::write(d.join("sub").join("b.tmp"), vec![0u8; 2000]).unwrap();
        assert_eq!(super::dir_size(&d), 5000);
        // Nothing is old today; everything is in two days
        assert!(super::old_files(&d, 1, SystemTime::now()).is_empty());
        let mut v = super::old_files(&d, 1, SystemTime::now() + Duration::from_secs(2 * 86_400));
        v.sort();
        assert_eq!(v.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(super::mb(5 << 20), "5 MB");
        assert_eq!(super::mb(3 << 29), "1.5 GB");
    }
}
