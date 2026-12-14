//! Listening ports (dev servers) in the search box: "puertos", "ports", "localhost".
//! Enter opens http://localhost:<port>; Ctrl+Enter kills the owning process.

use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::System::Threading::*;

/// Windows services that always listen: not the user's.
const SYSTEM: [&str; 9] = ["svchost.exe", "lsass.exe", "wininit.exe", "services.exe", "spoolsv.exe", "system", "searchhost.exe", "msedgewebview2.exe", "nvcontainer.exe"];

#[derive(Clone, Debug, PartialEq)]
pub struct Puerto { pub puerto: u16, pub pid: u32, pub exe: String }

pub fn consulta(q: &str) -> bool { ["puertos", "puerto", "ports", "port", "localhost", "servidores", "servers"].contains(&q.trim().to_lowercase().as_str()) }

/// Listening TCP table with owner pid (IPv4 or IPv6). Ports come in network byte order.
fn table(af: u32) -> Vec<(u16, u32)> {
    unsafe {
        let mut n = 0u32;
        let _ = GetExtendedTcpTable(None, &mut n, false, af, TCP_TABLE_OWNER_PID_LISTENER, 0);
        if n == 0 { return Vec::new(); }
        let mut buf = vec![0u8; n as usize + 256];
        if GetExtendedTcpTable(Some(buf.as_mut_ptr() as _), &mut n, false, af, TCP_TABLE_OWNER_PID_LISTENER, 0) != 0 { return Vec::new(); }
        let count = *(buf.as_ptr() as *const u32) as usize;
        let mut out = Vec::with_capacity(count);
        if af == 2 {
            let t = buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
            for r in std::slice::from_raw_parts((*t).table.as_ptr(), count) { out.push((u16::from_be(r.dwLocalPort as u16), r.dwOwningPid)); }
        } else {
            let t = buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID;
            for r in std::slice::from_raw_parts((*t).table.as_ptr(), count) { out.push((u16::from_be(r.dwLocalPort as u16), r.dwOwningPid)); }
        }
        out
    }
}

/// Merges IPv4 and IPv6, drops system processes and duplicates, sorts by port.
pub fn depurar(v: Vec<(u16, u32, String)>) -> Vec<Puerto> {
    let mut out: Vec<Puerto> = Vec::new();
    for (port, pid, exe) in v {
        if pid <= 4 || exe.is_empty() || SYSTEM.contains(&exe.to_lowercase().as_str()) || out.iter().any(|p| p.puerto == port) { continue; }
        out.push(Puerto { puerto: port, pid, exe });
    }
    out.sort_by_key(|p| p.puerto);
    out
}

pub fn escuchando() -> Vec<Puerto> {
    if crate::sys::demo() {
        return vec![Puerto { puerto: 3000, pid: 1, exe: "node.exe".into() }, Puerto { puerto: 5173, pid: 2, exe: "node.exe".into() }, Puerto { puerto: 8080, pid: 3, exe: "java.exe".into() }];
    }
    let mut v = table(2);
    v.extend(table(23));
    let v = v.into_iter().map(|(p, pid)| (p, pid, crate::sys::process_path(pid).and_then(|s| s.rsplit('\\').next().map(str::to_string)).unwrap_or_default())).collect();
    depurar(v)
}

/// Kills that process only (by pid).
pub fn cerrar(pid: u32) {
    if pid <= 4 || crate::sys::demo() { return; }
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) { let _ = TerminateProcess(h, 1); let _ = CloseHandle(h); }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn filters_and_sorts() {
        let v = super::depurar(vec![(8080, 30, "java.exe".into()), (135, 900, "svchost.exe".into()), (3000, 20, "node.exe".into()), (3000, 20, "node.exe".into()), (445, 4, "System".into()), (49664, 1852, String::new())]);
        assert_eq!(v.iter().map(|p| p.puerto).collect::<Vec<_>>(), vec![3000, 8080]);
        assert!(super::consulta(" Puertos "));
    }

    /// Real: only reads this machine's table.
    #[test]
    #[ignore]
    fn real_ports() {
        for p in super::escuchando() { eprintln!("{} {} {}", p.puerto, p.pid, p.exe); }
    }
}
