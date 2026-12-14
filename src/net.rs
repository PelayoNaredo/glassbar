//! HTTP(S) GET through WinHTTP for the news and stocks widgets: generic user agent, short
//! timeouts, size cap. Only the URL is sent, no cookies or user data.

/// Generic agent: no app name or version, so it identifies nobody.
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
const MAX: usize = 4 << 20;

/// (secure, host, port, path with query).
pub(crate) fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") { (true, r) } else { (false, url.strip_prefix("http://")?) };
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let (hostport, path) = rest.split_at(cut);
    let path = if path.is_empty() { "/".to_string() } else if path.starts_with('?') { format!("/{path}") } else { path.to_string() };
    let def = if secure { 443 } else { 80 };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => (h, p.parse().ok()?),
        _ => (hostport, def),
    };
    if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == '@') { return None; }
    Some((secure, host.to_string(), port, path))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fail {
    /// Unparseable address, or not http/https.
    Url,
    /// No response: offline, unknown server or timeout.
    Net,
    /// Non-2xx status code.
    Status(u32),
    TooBig,
}

impl Fail {
    pub(crate) fn message(self) -> String {
        match self {
            Fail::Url => crate::i18n::t("La dirección no es válida").into(),
            Fail::Net => crate::i18n::t("No responde (¿sin conexión?)").into(),
            Fail::Status(404) => crate::i18n::t("No existe (error 404)").into(),
            Fail::Status(c) => crate::i18n::tf("El servidor contestó con un error ({})", &[&c]),
            Fail::TooBig => crate::i18n::t("Es demasiado grande").into(),
        }
    }
}

pub(crate) fn get(url: &str) -> Option<Vec<u8>> { fetch(url).ok() }

pub(crate) fn fetch(url: &str) -> Result<Vec<u8>, Fail> { fetch_ex(url, MAX).map(|g| g.0) }

/// Is this an internet host (not localhost, LAN, or an ambiguous bare IP)? Feed content must
/// not make Glassbar hit devices on the local network.
pub(crate) fn public_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || h.starts_with('[') || !h.contains('.') { return false; }
    for bad in [".localhost", ".local", ".internal", ".lan", ".home", ".home.arpa", ".corp"] {
        if h.ends_with(bad) { return false; }
    }
    if let Ok(ip) = h.parse::<std::net::Ipv4Addr>() {
        let o = ip.octets();
        return !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast()
            || o[0] == 0 || (o[0] == 100 && (64..128).contains(&o[1])) || o[0] >= 224);
    }
    // Not all digits ("2130706433" is an IP too) and no hex labels ("0x7f.1"): some
    // libraries parse those as IPs
    h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !h.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !h.split('.').any(|l| l.starts_with("0x"))
}

fn public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v) => public_host(&v.to_string()),
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() { return public_host(&v4.to_string()); }
            // Global unicast (2000::/3) only. 6to4 (2002::/16) is judged by its embedded IPv4;
            // Teredo (2001::/32) and documentation (2001:db8::/32) are rejected
            let s = v.segments();
            if (s[0] & 0xe000) != 0x2000 { return false; }
            if s[0] == 0x2002 {
                return public_host(&std::net::Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8).to_string());
            }
            !(s[0] == 0x2001 && (s[1] == 0 || s[1] == 0x0db8))
        }
    }
}

/// All resolved addresses must be public (a public name can resolve to a LAN IP). Unresolvable fails.
fn resolves_public(host: &str, port: u16) -> bool {
    use std::net::ToSocketAddrs;
    match (host, port).to_socket_addrs() {
        Ok(it) => { let v: Vec<_> = it.collect(); !v.is_empty() && v.iter().all(|a| public_ip(a.ip())) }
        Err(_) => false,
    }
}

/// Resolves a redirect `Location` against the URL it came from.
fn join_url(base: &str, loc: &str) -> Option<String> {
    let loc = loc.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") { return Some(loc.to_string()); }
    let (secure, host, port, path) = split_url(base)?;
    let scheme = if secure { "https" } else { "http" };
    if let Some(r) = loc.strip_prefix("//") { return Some(format!("{scheme}://{r}")); }
    let def = if secure { 443 } else { 80 };
    let origin = if port == def { format!("{scheme}://{host}") } else { format!("{scheme}://{host}:{port}") };
    if loc.starts_with('/') { return Some(format!("{origin}{loc}")); }
    let dir = path.split('?').next().unwrap_or("/");
    let dir = &dir[..dir.rfind('/').map_or(0, |i| i + 1)];
    Some(format!("{origin}{}{loc}", if dir.is_empty() { "/" } else { dir }))
}

/// GET for feed-supplied URLs. Every hop is validated (public name, public IPs only); redirects are
/// followed here, not by WinHTTP, so each target is rechecked (max 5).
pub(crate) fn fetch_public(url: &str, max: usize) -> Result<(Vec<u8>, String), Fail> {
    let mut u = url.to_string();
    for _ in 0..6 {
        let (_, host, port, _) = split_url(&u).ok_or(Fail::Url)?;
        if !public_host(&host) || !resolves_public(&host, port) { return Err(Fail::Url); }
        match hop(&u, max, true)? {
            Hop::Body(b, c) => return Ok((b, c)),
            Hop::Redirect(loc) => u = join_url(&u, &loc).ok_or(Fail::Url)?,
        }
    }
    Err(Fail::Net)
}

/// Is the connected remote IP public? `WINHTTP_CONNECTION_INFO` is a size plus two 8-aligned
/// 128-byte `SOCKADDR_STORAGE`s, read by hand to avoid WinSock. Unknown counts as not public.
fn connected_public(r: *mut core::ffi::c_void) -> bool {
    use windows::Win32::Networking::WinHttp::{WinHttpQueryOption, WINHTTP_OPTION_CONNECTION_INFO};
    #[repr(C)]
    struct Info { cb: u32, local: [u64; 16], remote: [u64; 16] }
    let mut info = Info { cb: std::mem::size_of::<Info>() as u32, local: [0; 16], remote: [0; 16] };
    let mut len = info.cb;
    if unsafe { WinHttpQueryOption(r, WINHTTP_OPTION_CONNECTION_INFO, Some(&mut info as *mut Info as _), &mut len) }.is_err() { return false; }
    let b: Vec<u8> = info.remote.iter().flat_map(|w| w.to_ne_bytes()).collect();
    sockaddr_ip(&b).is_some_and(public_ip)
}

/// Runs once TCP connects, before TLS or any request byte. `ctx` points to `hop`'s `AtomicBool`;
/// a non-public IP sets it and closes the request so `WinHttpSendRequest` fails.
unsafe extern "system" fn on_connect(h: *mut core::ffi::c_void, ctx: usize, status: u32, info: *mut core::ffi::c_void, len: u32) {
    use windows::Win32::Networking::WinHttp::*;
    if status != WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER || ctx == 0 || info.is_null() { return; }
    // `info` is the server IP as UTF-16 text; `len` is in chars (including the NUL), not bytes
    let n = (len as usize).min(64);
    let w = unsafe { std::slice::from_raw_parts(info as *const u16, n) };
    let txt = String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(n)]);
    let ip = txt.trim().trim_start_matches('[').split(['%', ']']).next().unwrap_or("").parse::<std::net::IpAddr>();
    if !ip.is_ok_and(public_ip) {
        let flag = unsafe { &*(ctx as *const std::sync::atomic::AtomicBool) };
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = unsafe { WinHttpCloseHandle(h) };
    }
}

/// IP from raw `SOCKADDR_STORAGE` bytes (family 2 = IPv4, 23 = IPv6).
fn sockaddr_ip(b: &[u8]) -> Option<std::net::IpAddr> {
    match u16::from_ne_bytes([*b.first()?, *b.get(1)?]) {
        2 => Some(std::net::Ipv4Addr::new(b[4], b[5], b[6], b[7]).into()),
        23 => { let a: [u8; 16] = b.get(8..24)?.try_into().ok()?; Some(std::net::Ipv6Addr::from(a).into()) }
        _ => None,
    }
}

enum Hop {
    Body(Vec<u8>, String),
    /// 3xx with its `Location` (only in manual redirect mode).
    Redirect(String),
}

/// GET with a size cap → (body, lowercase content type). An announced size over the cap isn't downloaded.
pub(crate) fn fetch_ex(url: &str, max: usize) -> Result<(Vec<u8>, String), Fail> {
    match hop(url, max, false)? {
        Hop::Body(b, c) => Ok((b, c)),
        Hop::Redirect(_) => Err(Fail::Net),
    }
}

/// One request. With `manual`, redirects aren't followed; their target is returned.
fn hop(url: &str, max: usize, manual: bool) -> Result<Hop, Fail> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;
    let (secure, host, port, path) = split_url(url).ok_or(Fail::Url)?;
    unsafe {
        let s = WinHttpOpen(&HSTRING::from(UA), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if s.is_null() { return Err(Fail::Net); }
        // Resolve, connect, send, receive: never hang for a minute when offline
        let _ = WinHttpSetTimeouts(s, 5000, 6000, 6000, 10000);
        let c = WinHttpConnect(s, &HSTRING::from(host.as_str()), port, 0);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let mut r = if c.is_null() { std::ptr::null_mut() } else {
            WinHttpOpenRequest(c, &HSTRING::from("GET"), &HSTRING::from(path.as_str()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags)
        };
        // WinHTTP re-resolves the name, which may now point elsewhere (DNS rebinding), so the
        // connected IP is checked right after TCP connect, before TLS or any request byte.
        let blocked = std::sync::atomic::AtomicBool::new(false);
        if manual && !r.is_null()
            && WinHttpSetStatusCallback(r, Some(on_connect), WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER, 0).map(|f| f as usize) == Some(usize::MAX) {
            for h in [r, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
            return Err(Fail::Net);
        }
        // If auto-redirects can't be disabled, don't request: they would skip revalidation
        if manual && !r.is_null()
            && WinHttpSetOption(Some(r as _), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes())).is_err() {
            for h in [r, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
            return Err(Fail::Net);
        }
        let mut out = Vec::new();
        let mut redirect: Option<String> = None;
        let mut res: Result<(), Fail> = if !r.is_null()
            && WinHttpSendRequest(r, None, None, 0, 0, &blocked as *const _ as usize).is_ok()
            && WinHttpReceiveResponse(r, std::ptr::null_mut()).is_ok() { Ok(()) } else { Err(Fail::Net) };
        if blocked.load(std::sync::atomic::Ordering::SeqCst) {
            // The callback already closed the request
            r = std::ptr::null_mut();
            res = Err(Fail::Url);
        }
        // Second check, in case a reused connection skipped the callback
        if manual && res.is_ok() && !connected_public(r) { res = Err(Fail::Url); }
        if res.is_ok() {
            let mut code = 0u32;
            let mut len = 4u32;
            let q = WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as _), &mut len, std::ptr::null_mut());
            if q.is_err() { res = Err(Fail::Net); }
            else if manual && [301, 302, 303, 307, 308].contains(&code) {
                let mut buf = [0u16; 1024];
                let mut len = (buf.len() * 2) as u32;
                res = Err(Fail::Status(code));
                if WinHttpQueryHeaders(r, WINHTTP_QUERY_LOCATION, PCWSTR::null(), Some(buf.as_mut_ptr() as _), &mut len, std::ptr::null_mut()).is_ok() {
                    redirect = Some(String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]));
                }
            }
            else if !(200..300).contains(&code) { res = Err(Fail::Status(code)); }
        }
        let mut ctype = String::new();
        if res.is_ok() {
            // Announced size over the cap: don't download
            let mut n = 0u32;
            let mut len = 4u32;
            if WinHttpQueryHeaders(r, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut n as *mut u32 as _), &mut len, std::ptr::null_mut()).is_ok() && n as usize > max {
                res = Err(Fail::TooBig);
            }
            let mut buf = [0u16; 128];
            let mut len = (buf.len() * 2) as u32;
            if WinHttpQueryHeaders(r, WINHTTP_QUERY_CONTENT_TYPE, PCWSTR::null(), Some(buf.as_mut_ptr() as _), &mut len, std::ptr::null_mut()).is_ok() {
                ctype = String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]).trim().to_ascii_lowercase();
            }
        }
        if res.is_ok() {
            loop {
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(r, &mut avail).is_err() || avail == 0 { break; }
                let mut buf = vec![0u8; avail as usize];
                let mut read = 0u32;
                if WinHttpReadData(r, buf.as_mut_ptr() as _, avail, &mut read).is_err() { res = Err(Fail::Net); break; }
                out.extend_from_slice(&buf[..read as usize]);
                if out.len() > max { res = Err(Fail::TooBig); break; }
            }
        }
        for h in [r, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
        if let Some(loc) = redirect { return Ok(Hop::Redirect(loc)); }
        res.map(|_| Hop::Body(out, ctype))
    }
}

/// Percent-encodes everything except alphanumerics and `-._~`.
pub(crate) fn encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { o.push(b as char); } else { o += &format!("%{b:02X}"); }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_parts() {
        assert_eq!(split_url("https://news.google.com/rss?hl=es&gl=ES"), Some((true, "news.google.com".into(), 443, "/rss?hl=es&gl=ES".into())));
        assert_eq!(split_url("http://ejemplo.org:8080/feed.xml"), Some((false, "ejemplo.org".into(), 8080, "/feed.xml".into())));
        assert_eq!(split_url("https://ejemplo.org"), Some((true, "ejemplo.org".into(), 443, "/".into())));
        assert_eq!(split_url("https://ejemplo.org?x=1"), Some((true, "ejemplo.org".into(), 443, "/?x=1".into())));
        assert_eq!(split_url("ftp://ejemplo.org/a"), None);
        assert_eq!(split_url("https:///a"), None);
        assert_eq!(split_url("https://user@host/a"), None);
    }

    #[test]
    fn public_servers() {
        for ok in ["www.abc.es", "imagenes.20minutos.es", "i.blogs.es", "8.8.8.8", "ichef.bbci.co.uk"] { assert!(public_host(ok), "{ok}"); }
        for bad in ["localhost", "router.local", "nas.lan", "x.home.arpa", "192.168.1.1", "10.0.0.5", "172.16.3.4", "127.0.0.1",
            "169.254.1.1", "0.0.0.0", "100.64.0.1", "2130706433", "[::1]", "intranet", "", "a b.com", "239.1.1.1", "0x7f.1", "0x7f000001.com"] {
            assert!(!public_host(bad), "{bad}");
        }
        for (ip, ok) in [("8.8.8.8", true), ("2606:4700::1111", true), ("::1", false), ("fd00::1", false), ("fe80::1", false),
            ("::ffff:192.168.1.1", false), ("192.168.1.1", false), ("64:ff9b::c0a8:101", false), ("::c0a8:101", false),
            ("2002:c0a8:101::1", false), ("2002:808:808::1", true), ("2001::1", false), ("2001:db8::1", false), ("100::1", false),
            ("2a00:1450:4003::200e", true)] {
            assert_eq!(public_ip(ip.parse().unwrap()), ok, "{ip}");
        }
    }

    /// A connection to a LAN IP is cut before the request: the server gets zero bytes
    /// (`hop` is called directly to skip the name pre-check)
    #[test]
    fn cuts_before_sending_to_local_ip() {
        use std::io::Read;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            let mut b = [0u8; 64];
            s.read(&mut b).unwrap_or(0)
        });
        assert!(matches!(hop(&format!("http://127.0.0.1:{port}/x"), 1024, true), Err(Fail::Url)));
        assert_eq!(srv.join().unwrap(), 0, "server received request bytes");
    }

    #[test]
    fn sockaddr_to_ip() {
        let mut v4 = [0u8; 128];
        v4[..2].copy_from_slice(&2u16.to_ne_bytes()); v4[4..8].copy_from_slice(&[192, 168, 1, 9]);
        assert_eq!(sockaddr_ip(&v4), Some("192.168.1.9".parse().unwrap()));
        let mut v6 = [0u8; 128];
        v6[..2].copy_from_slice(&23u16.to_ne_bytes()); v6[8..24].copy_from_slice(&"2606:4700::1111".parse::<std::net::Ipv6Addr>().unwrap().octets());
        assert_eq!(sockaddr_ip(&v6), Some("2606:4700::1111".parse().unwrap()));
        assert_eq!(sockaddr_ip(&[0u8; 128]), None);
    }

    #[test]
    fn join_redirects() {
        let b = "https://a.com/x/y.html?q=1";
        assert_eq!(join_url(b, "https://b.org/z").as_deref(), Some("https://b.org/z"));
        assert_eq!(join_url(b, "//c.net/w").as_deref(), Some("https://c.net/w"));
        assert_eq!(join_url(b, "/raiz").as_deref(), Some("https://a.com/raiz"));
        assert_eq!(join_url(b, "otra.html").as_deref(), Some("https://a.com/x/otra.html"));
        assert_eq!(join_url("http://a.com:8080/p", "/q").as_deref(), Some("http://a.com:8080/q"));
    }

    #[test]
    fn encodes() {
        assert_eq!(encode("^IBEX"), "%5EIBEX");
        assert_eq!(encode("SAN.MC"), "SAN.MC");
        assert_eq!(encode("BTC-USD"), "BTC-USD");
        assert_eq!(encode("EURUSD=X"), "EURUSD%3DX");
    }

    /// Manual live test: `cargo test --release --offline -- --ignored real_network --nocapture`
    #[test]
    #[ignore]
    fn real_network() {
        let rss = get(crate::news::DEFAULT_FEED).expect("Google News responds");
        let items = crate::news::parse_feed(&crate::news::decode_text(&rss));
        println!("Google News: {} headlines; first: {:?}", items.len(), items.first());
        assert!(items.len() >= 5);
        for sym in ["^IBEX", "SAN.MC", "AAPL", "BTC-USD"] {
            let body = get(&crate::stocks::chart_url(sym)).expect("Yahoo responds");
            let q = crate::stocks::parse_chart(&String::from_utf8_lossy(&body), sym).expect("parses");
            println!("{sym}: {} {} ({:+.2} %) {} points", q.price, q.currency, q.change_pct(), q.closes.len());
            assert!(q.price > 0.0 && !q.closes.is_empty());
        }
    }
}
