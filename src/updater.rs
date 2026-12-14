//! Update check against GitHub releases: notifies once per version on the island and only downloads,
//! verifies (size + SHA-256) and runs the installer when the user presses «Actualizar». Installed copy only.

use crate::{i18n, install, sys};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const API: &str = "https://api.github.com/repos/PelayoNaredo/glassbar/releases/latest";
/// Beta channel: latest releases including prereleases.
const API_BETA: &str = "https://api.github.com/repos/PelayoNaredo/glassbar/releases?per_page=10";

/// Offer prereleases too?
pub fn beta() -> bool { sys::config_value("canal_beta").is_some_and(|v| v == "1") }
pub fn set_beta(on: bool) {
    if on { sys::set_config_value("canal_beta", "1"); } else { sys::remove_config_value("canal_beta"); }
    check(false);
}

/// Highest valid version from a `releases` list (prereleases included).
pub fn parse_beta(json: &str) -> Option<Release> {
    objects(json).into_iter().filter_map(|o| parse_release(o, true)).max_by(|a, b| {
        if is_newer(&a.version, &b.version) { std::cmp::Ordering::Greater } else if is_newer(&b.version, &a.version) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }
    })
}
const EXE: &str = "glassbar.exe";
/// Interval between automatic checks.
const CHECK_EVERY: u64 = 24 * 3600;
/// Delay after startup so it does not compete with logon work.
const INITIAL_DELAY: Duration = Duration::from_secs(90);

/// A published release with its `glassbar.exe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// «0.10.0» (no leading v)
    pub version: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex SHA-256
    pub sha256: String,
}

/// Top-level fields of a JSON object: (name, raw value). Strings are unquoted with only `\"` and `\\`
/// unescaped; nested objects and arrays are returned raw.
pub(crate) fn fields(obj: &str) -> Vec<(String, String)> {
    let b = obj.as_bytes();
    let mut out = Vec::new();
    let Some(mut i) = obj.find('{').map(|p| p + 1) else { return out };
    // String starting at the quote at `i`: (content, index after the closing quote)
    let read_str = |mut i: usize| -> Option<(String, usize)> {
        let mut s = String::new();
        i += 1;
        let mut start = i;
        while i < b.len() {
            match b[i] {
                b'\\' if i + 1 < b.len() => { s.push_str(&obj[start..i]); s.push(b[i + 1] as char); i += 2; start = i; }
                b'"' => { s.push_str(&obj[start..i]); return Some((s, i + 1)); }
                _ => i += 1,
            }
        }
        None
    };
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') { i += 1; }
        if i >= b.len() || b[i] == b'}' || b[i] != b'"' { break; }
        let Some((k, j)) = read_str(i) else { break };
        i = j;
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b':') { i += 1; }
        if i >= b.len() { break; }
        if b[i] == b'"' {
            let Some((v, j)) = read_str(i) else { break };
            out.push((k, v));
            i = j;
        } else {
            // Number, literal, object or array: up to the next top-level comma or brace
            let start = i;
            let mut depth = 0i32;
            let mut in_str = false;
            while i < b.len() {
                let c = b[i];
                if in_str {
                    if c == b'\\' { i += 1; } else if c == b'"' { in_str = false; }
                } else {
                    match c {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' if depth == 0 => break,
                        b'}' | b']' => depth -= 1,
                        b',' if depth == 0 => break,
                        _ => {}
                    }
                }
                i += 1;
            }
            out.push((k, obj[start..i.min(b.len())].trim().to_string()));
        }
    }
    out
}

/// Raw objects of a JSON array (`[{…},{…}]`).
pub(crate) fn objects(list: &str) -> Vec<&str> {
    let b = list.as_bytes();
    let mut out = Vec::new();
    let (mut depth, mut start, mut in_str, mut i) = (0i32, 0usize, false, 0usize);
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' { i += 1; } else if c == b'"' { in_str = false; }
        } else {
            match c {
                b'"' => in_str = true,
                b'{' => { if depth == 0 { start = i; } depth += 1; }
                b'}' => { depth -= 1; if depth == 0 { out.push(&list[start..=i]); } }
                _ => {}
            }
        }
        i += 1;
    }
    out
}

/// Release from `releases/latest` if it has `glassbar.exe` with a SHA-256. Drafts and prereleases
/// are ignored.
pub fn parse(json: &str) -> Option<Release> { parse_release(json, false) }

fn parse_release(json: &str, prereleases: bool) -> Option<Release> {
    let top = fields(json);
    let get = |k: &str| top.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    if get("draft") == Some("true") || (!prereleases && get("prerelease") == Some("true")) { return None; }
    let tag = get("tag_name")?;
    install::version(tag)?;
    let assets = get("assets")?;
    for a in objects(assets) {
        let f = fields(a);
        let g = |k: &str| f.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        if g("name").as_deref() != Some(EXE) { continue; }
        let url = g("browser_download_url")?;
        // Only downloads from this GitHub repository
        if !url.starts_with("https://github.com/PelayoNaredo/glassbar/releases/download/") { return None; }
        let size = g("size")?.parse().ok()?;
        let sha = g("digest")?.strip_prefix("sha256:")?.to_lowercase();
        if sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
        return Some(Release { version: tag.trim().trim_start_matches(['v', 'V']).to_string(), url, size, sha256: sha });
    }
    None
}

/// Is `other` newer than `own`?
pub fn is_newer(other: &str, own: &str) -> bool {
    // Same number: the final release beats its beta (0.13.0 > 0.13.0-beta.2)
    let is_pre = |s: &str| s.trim().trim_start_matches(['v', 'V']).contains('-');
    matches!((install::version(other), install::version(own)), (Some(a), Some(b)) if a > b || (a == b && is_pre(own) && !is_pre(other)))
}

/// Hex SHA-256.
pub fn sha256(data: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::*;
    let mut h = [0u8; 32];
    unsafe { let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut h); }
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// HTTPS GET following redirects (GitHub redirects to its file store). Only 200 is accepted;
/// `max` caps the byte count.
fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;
    let rest = url.strip_prefix("https://").ok_or("url")?;
    let (host, path) = rest.split_at(rest.find('/').ok_or("url")?);
    let ua = HSTRING::from(format!("Glassbar/{}", env!("CARGO_PKG_VERSION")));
    unsafe {
        let s = WinHttpOpen(&ua, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if s.is_null() { return Err("WinHttpOpen".into()); }
        let _ = WinHttpSetTimeouts(s, 10_000, 10_000, 15_000, 30_000);
        let c = WinHttpConnect(s, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let r = if c.is_null() { std::ptr::null_mut() } else {
            WinHttpOpenRequest(c, &HSTRING::from("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)
        };
        let headers: Vec<u16> = "Accept: application/vnd.github+json, application/octet-stream\r\n".encode_utf16().collect();
        let mut res = Err(i18n::t("Sin conexión").to_string());
        if !r.is_null() && WinHttpSendRequest(r, Some(&headers), None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(r, std::ptr::null_mut()).is_ok() {
            let mut code = 0u32;
            let mut len = 4u32;
            let _ = WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as _), &mut len, std::ptr::null_mut());
            if code != 200 {
                res = Err(format!("HTTP {code}"));
            } else {
                let mut out = Vec::new();
                res = loop {
                    let mut avail = 0u32;
                    if WinHttpQueryDataAvailable(r, &mut avail).is_err() { break Err(i18n::t("Se cortó la descarga").to_string()); }
                    if avail == 0 { break Ok(std::mem::take(&mut out)); }
                    let mut buf = vec![0u8; avail as usize];
                    let mut read = 0u32;
                    if WinHttpReadData(r, buf.as_mut_ptr() as _, avail, &mut read).is_err() { break Err(i18n::t("Se cortó la descarga").to_string()); }
                    out.extend_from_slice(&buf[..read as usize]);
                    if out.len() > max { break Err(i18n::t("La descarga es demasiado grande").to_string()); }
                };
            }
        }
        for h in [r, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
        res
    }
}

/// 0 = idle; 1 = checking; 2 = up to date; 3 = update available; 4 = downloading; 5 = failed
static STATE: AtomicU8 = AtomicU8::new(0);
static LATEST: Mutex<Option<Release>> = Mutex::new(None);
static ERROR: Mutex<String> = Mutex::new(String::new());

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status { #[default] Nothing, Checking, UpToDate, Available(String), Downloading, Failed(String) }

pub fn status() -> Status {
    match STATE.load(Ordering::Relaxed) {
        1 => Status::Checking,
        2 => Status::UpToDate,
        3 => LATEST.lock().unwrap().as_ref().map(|r| Status::Available(r.version.clone())).unwrap_or(Status::Nothing),
        4 => Status::Downloading,
        5 => Status::Failed(ERROR.lock().unwrap().clone()),
        _ => Status::Nothing,
    }
}

/// Available newer version (for the island notice).
pub fn newest() -> Option<String> { LATEST.lock().unwrap().as_ref().map(|r| r.version.clone()) }

/// «Buscar actualizaciones» setting (on unless disabled).
pub fn enabled() -> bool { !sys::config_value("buscar_actualizaciones").is_some_and(|v| v.eq_ignore_ascii_case("no")) }
pub fn set_enabled(on: bool) {
    if on { sys::remove_config_value("buscar_actualizaciones"); } else { sys::set_config_value("buscar_actualizaciones", "no"); }
    if on { check(false); }
}

/// Can this copy self-update? (installed only; not a loose or freshly built exe)
pub fn can_update() -> bool { FAKED.load(Ordering::Relaxed) || (install::installed() && !install::is_dev_build(&install::current_exe().to_string_lossy())) }

/// Offscreen render (`panelshot`): pretend this copy is installed and `v` was released.
static FAKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn fake(v: Option<&str>) {
    FAKED.store(true, Ordering::Relaxed);
    match v {
        Some(v) => {
            *LATEST.lock().unwrap() = Some(Release { version: v.into(), url: String::new(), size: 0, sha256: String::new() });
            STATE.store(3, Ordering::Relaxed);
        }
        None => { *LATEST.lock().unwrap() = None; STATE.store(2, Ordering::Relaxed); }
    }
}

fn now_secs() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

fn refresh_ui() { crate::repaint_bar(); crate::settings::refresh(); }

/// Checks now on another thread. `notify`: show the island notice for a not-yet-announced version.
pub fn check(notify: bool) {
    // Never two at once, nor during a download
    if STATE.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |e| (e != 1 && e != 4).then_some(1)).is_err() { return; }
    refresh_ui();
    std::thread::spawn(move || {
        let b = beta();
        let r = get(if b { API_BETA } else { API }, 2 * 1024 * 1024).and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()));
        let parsed = r.ok().as_deref().map(|j| if b { parse_beta(j) } else { parse(j) });
        // Only counts if GitHub answered: with no network at startup it retries next hour
        if parsed.is_some() { sys::set_config_value("actualizacion_comprobada", &now_secs().to_string()); }
        match parsed.flatten() {
            Some(rel) if is_newer(&rel.version, env!("CARGO_PKG_VERSION")) => {
                let v = rel.version.clone();
                *LATEST.lock().unwrap() = Some(rel);
                STATE.store(3, Ordering::Relaxed);
                // Once per version; skipped (left for later) while presenting
                if notify && !crate::profiles::presenting() && sys::config_value("actualizacion_avisada").as_deref() != Some(v.as_str()) {
                    sys::set_config_value("actualizacion_avisada", &v);
                    crate::live::show(crate::live::Hud::Update, 6000);
                }
            }
            Some(_) => STATE.store(2, Ordering::Relaxed),
            // Keep offering an update we already knew about
            None if LATEST.lock().unwrap().is_some() => STATE.store(3, Ordering::Relaxed),
            None => { *ERROR.lock().unwrap() = i18n::t("No se pudo comprobar").to_string(); STATE.store(5, Ordering::Relaxed); }
        }
        refresh_ui();
    });
}

/// Startup: checks after a delay, then once a day.
pub fn start() {
    if !can_update() { return; }
    std::thread::spawn(|| {
        std::thread::sleep(INITIAL_DELAY);
        loop {
            let last = sys::config_value("actualizacion_comprobada").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            if enabled() && now_secs().saturating_sub(last) >= CHECK_EVERY { check(true); }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

/// «Actualizar»: downloads, verifies and runs the new exe, which closes this bar and installs itself.
pub fn update() {
    let Some(rel) = LATEST.lock().unwrap().clone() else { return };
    if !can_update() || STATE.swap(4, Ordering::Relaxed) == 4 { return; }
    refresh_ui();
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let data = get(&rel.url, 64 * 1024 * 1024)?;
            if data.len() as u64 != rel.size || sha256(&data) != rel.sha256 {
                return Err(i18n::t("La descarga no coincide con la publicada").to_string());
            }
            let dir = std::env::temp_dir().join(format!("glassbar-{}", rel.version));
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let exe = dir.join(EXE);
            std::fs::write(&exe, &data).map_err(|e| e.to_string())?;
            // Re-read from disk so exactly the verified bytes are run
            if std::fs::read(&exe).map(|d| sha256(&d)).ok().as_deref() != Some(rel.sha256.as_str()) {
                return Err(i18n::t("La descarga no coincide con la publicada").to_string());
            }
            std::process::Command::new(&exe).current_dir(&dir).args(["--instalar", "--silencioso", "--mantener-arranque"]).spawn().map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = res {
            *ERROR.lock().unwrap() = e;
            STATE.store(5, Ordering::Relaxed);
            refresh_ui();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"url":"x","tag_name":"v0.10.0","name":"Glassbar v0.10.0","draft":false,"prerelease":false,
      "author":{"login":"a","name":"no"},"body":"llaves {sueltas} y \"comillas\", y una coma",
      "assets":[{"name":"glassbar-v0.10.0-windows-x64.zip","size":10,"digest":"sha256:00","browser_download_url":"https://github.com/PelayoNaredo/glassbar/releases/download/v0.10.0/g.zip"},
        {"url":"u","uploader":{"login":"b","name":"glassbar.exe"},"name":"glassbar.exe","size":3458560,
         "digest":"sha256:71798232CD027E276A11A3163290BDFFDBDB84D3BCF17F57742FBD7B12C40AA1",
         "browser_download_url":"https://github.com/PelayoNaredo/glassbar/releases/download/v0.10.0/glassbar.exe"}]}"#;

    #[test]
    fn beta_channel() {
        let beta = JSON.replace("v0.10.0", "v0.11.0-beta.1").replace("\"prerelease\":false", "\"prerelease\":true");
        // Without beta a prerelease is ignored; with beta the highest one wins
        assert!(parse(&beta).is_none());
        let list = format!("[{JSON},{beta}]");
        assert_eq!(parse_beta(&list).unwrap().version, "0.11.0-beta.1");
        // The final release is newer than its beta, not the other way round
        assert!(is_newer("0.11.0", "0.11.0-beta.1"));
        assert!(!is_newer("0.11.0-beta.1", "0.11.0"));
        assert!(is_newer("0.11.0-beta.1", "0.10.0"));
    }

    #[test]
    fn parses_release() {
        let r = parse(JSON).unwrap();
        assert_eq!(r.version, "0.10.0");
        assert_eq!(r.size, 3458560);
        assert_eq!(r.sha256, "71798232cd027e276a11a3163290bdffdbdb84d3bcf17f57742fbd7b12c40aa1");
        assert!(r.url.ends_with("/glassbar.exe"));
    }

    #[test]
    fn rejects_odd_input() {
        // Prerelease, no SHA-256 or another host: rejected
        assert!(parse(&JSON.replace("\"prerelease\":false", "\"prerelease\":true")).is_none());
        assert!(parse(&JSON.replace("sha256:71798232", "md5:71798232")).is_none());
        assert!(parse(&JSON.replace("https://github.com/PelayoNaredo/glassbar/releases/download/v0.10.0/glassbar.exe", "https://evil.example/glassbar.exe")).is_none());
        assert!(parse("no es json").is_none());
    }

    #[test]
    fn versions() {
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(!is_newer("0.9.0", "0.9.0"));
        assert!(!is_newer("0.8.1", "0.9.0"));
        assert!(!is_newer("raro", "0.9.0"));
    }

    /// Against real GitHub (network): `cargo test -- --ignored real_network`
    #[test]
    #[ignore]
    fn real_network() {
        let json = String::from_utf8(get(API, 512 * 1024).unwrap()).unwrap();
        let r = parse(&json).expect("la última release trae glassbar.exe con su SHA-256");
        let data = get(&r.url, 64 * 1024 * 1024).unwrap();
        assert_eq!(data.len() as u64, r.size);
        assert_eq!(sha256(&data), r.sha256);
        assert!(&data[..2] == b"MZ");
    }

    #[test]
    fn sha() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
