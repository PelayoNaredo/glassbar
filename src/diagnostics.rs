//! Diagnostics to paste into an issue (no user name, paths, city or anchors) and the one-time
//! "what's new" notice when a new version first starts.

use crate::{i18n, sys};

/// Release page of the running version.
pub fn whats_new_url() -> String { format!("https://github.com/PelayoNaredo/glassbar/releases/tag/v{}", env!("CARGO_PKG_VERSION")) }

/// Always in English: it is for whoever reads the issue.
pub fn text() -> String {
    let b = |v: bool| if v { "on" } else { "off" };
    let mut s = format!("Glassbar {} ({})\n", env!("CARGO_PKG_VERSION"), if crate::install::installed() { "installed" } else { "portable" });
    s += &format!("Windows: {}\n", windows_text());
    let (screens, ib, id) = crate::displays::selection();
    for (i, p) in screens.iter().enumerate() {
        s += &format!("Display {}: {}x{} at {},{} · {}%{}{}{}\n", i + 1, p.width(), p.rc.bottom - p.rc.top, p.rc.left, p.rc.top, scale(p),
            if p.primary { " · primary" } else { "" }, if i == ib { " · bar" } else { "" }, if i == id { " · dock" } else { "" });
    }
    let d = crate::dock::opts();
    s += &format!("Bar: {} · solid {} · autohide {} · all displays {}\n", if crate::bar_bottom() { "bottom" } else { "top" }, b(crate::solid_bar()), b(crate::autohide::enabled()), b(crate::displays::on_all()));
    s += &format!("Dock: {} · {} · autohide {} · magnify {} · hide taskbar {}\n", b(d.on), match d.edge { crate::dock::model::Edge::Left => "left", crate::dock::model::Edge::Bottom => "bottom", crate::dock::model::Edge::Right => "right" }, b(d.autohide), b(d.magnify), b(d.hide_taskbar));
    s += &format!("Widgets: {} · language {} · reduced motion {}\n", b(crate::desk::enabled()), i18n::code(), b(crate::deskv3::reduced()));
    s += &format!("Alt+Tab: {}\n", b(crate::dock::alttab::enabled()));
    for (name, n) in [("crash.log", 3usize), ("graficos.log", 2), ("bloqueos.log", 2), ("errores.log", 2)] {
        let tail = tail(&(sys::config_dir() + "\\" + name), n);
        if !tail.is_empty() { s += &format!("{name}:\n{tail}"); }
    }
    s
}

/// Copies the diagnostics and says so on the island.
pub fn copy() {
    crate::deskw::copy_text(&text());
    crate::live::show(crate::live::Hud::Copied, 1500);
}

fn windows_text() -> String {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE as LM;
    let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let build = crate::deskv3::reg_sz(LM, nt, "CurrentBuildNumber").unwrap_or_default();
    let dv = crate::deskv3::reg_sz(LM, nt, "DisplayVersion").unwrap_or_default();
    format!("{} {dv} ({build})", if build.parse::<u32>().unwrap_or(0) >= 22000 { "11" } else { "10" })
}

/// Display scale in percent (100 if unknown).
fn scale(p: &crate::displays::Display) -> u32 {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut x, mut y) = (96u32, 96u32);
    if !p.is_test() { unsafe { let _ = GetDpiForMonitor(p.hmonitor(), MDT_EFFECTIVE_DPI, &mut x, &mut y); } }
    x * 100 / 96
}

/// Last `n` lines of a log, with user paths scrubbed.
fn tail(path: &str, n: usize) -> String {
    let Ok(txt) = std::fs::read_to_string(path) else { return String::new() };
    let v: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
    v[v.len().saturating_sub(n)..].iter().map(|l| format!("  {}\n", scrub(l))).collect()
}

/// Removes the user name from paths ("C:\Users\ana\…" -> "C:\Users\…\…").
fn scrub(l: &str) -> String {
    // ASCII lowercase keeps byte offsets (to_lowercase may change lengths: "İ")
    let low = l.to_ascii_lowercase();
    let Some(i) = low.find("\\users\\") else { return l.to_string() };
    let start = i + "\\users\\".len();
    let end = l[start..].find('\\').map(|k| start + k).unwrap_or(l.len());
    format!("{}…{}", &l[..start], &l[end..])
}

/// Installed copy only: the first start of a new version (after an older one) shows the notice once.
/// A fresh install just records the version.
pub fn whats_new_at_start() {
    if sys::demo() { return; }
    let now = env!("CARGO_PKG_VERSION");
    let before = sys::config_value("version_vista");
    // New version: back up the old config (restorable via "import all settings").
    if let Some(v) = before.as_deref().filter(|v| *v != now) { crate::profiles::backup_on_update(v); }
    if !crate::install::installed() {
        if before.as_deref() != Some(now) { sys::set_config_value("version_vista", now); }
        return;
    }
    if before.as_deref() == Some(now) { return; }
    sys::set_config_value("version_vista", now);
    if before.is_none() { return; }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(5));
        if !crate::profiles::presenting() { crate::live::show(crate::live::Hud::WhatsNew, 7000); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_omit_user_name() {
        assert_eq!(scrub(r"hilo main: fallo (C:\Users\ana\Desktop\macbar\src\desk.rs:226)"), r"hilo main: fallo (C:\Users\…\Desktop\macbar\src\desk.rs:226)");
        assert_eq!(scrub("interfaz parada 2.0 s"), "interfaz parada 2.0 s");
        assert_eq!(scrub(r"İİ C:\Users\ana\x"), r"İİ C:\Users\…\x");
        assert!(whats_new_url().ends_with(concat!("/v", env!("CARGO_PKG_VERSION"))));
    }
}
