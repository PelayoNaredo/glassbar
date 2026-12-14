//! Docker containers and WSL distros in search («docker», «wsl»): status, start and stop. Docker only
//! if its CLI is on PATH; WSL via `wsl -l -v`, which does not boot any distro.

use std::os::windows::process::CommandExt;
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct Container { pub name: String, pub running: bool, pub status: String }

/// Parses `docker ps -a --format "{{.Names}}|{{.State}}|{{.Status}}"`.
pub fn parse_docker(text: &str) -> Vec<Container> {
    text.lines().filter_map(|l| {
        let mut p = l.trim().splitn(3, '|');
        let (n, st, s) = (p.next()?, p.next()?, p.next().unwrap_or(""));
        (!n.is_empty()).then(|| Container { name: n.into(), running: st == "running", status: s.into() })
    }).collect()
}

/// Parses `wsl -l -v` (UTF-16 output): «* Ubuntu    Running   2».
pub fn parse_wsl(text: &str) -> Vec<Container> {
    text.lines().skip(1).filter_map(|l| {
        let l = l.trim().trim_start_matches('*').trim();
        let mut c = l.split_whitespace();
        let (n, st) = (c.next()?, c.next()?);
        Some(Container { name: n.into(), running: st.eq_ignore_ascii_case("running"), status: st.into() })
    }).collect()
}

/// Runs and returns stdout if it succeeded; past `secs` the process is killed (a stuck Docker daemon).
fn run_output(prog: &str, args: &[&str], secs: u64) -> Option<Vec<u8>> {
    let o = crate::sys::output_timeout(std::process::Command::new(prog).args(args).creation_flags(NO_WINDOW), std::time::Duration::from_secs(secs)).ok()?;
    o.status.success().then_some(o.stdout)
}

pub fn docker() -> Option<Vec<Container>> {
    if crate::sys::demo() { return Some(vec![Container { name: "postgres".into(), running: true, status: "Up 2 hours".into() }, Container { name: "redis".into(), running: false, status: "Exited (0) 3 days ago".into() }]); }
    if !crate::ask_ai::in_path("docker") { return None; }
    Some(parse_docker(&String::from_utf8_lossy(&run_output("docker", &["ps", "-a", "--format", "{{.Names}}|{{.State}}|{{.Status}}"], 5)?)))
}

pub fn wsl() -> Option<Vec<Container>> {
    if crate::sys::demo() { return Some(vec![Container { name: "Ubuntu".into(), running: false, status: "Stopped".into() }]); }
    let b = run_output("wsl.exe", &["-l", "-v"], 5)?;
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(parse_wsl(&String::from_utf16_lossy(&u).replace('\0', "")))
}

/// Names passed to docker and wsl: only characters those tools allow in a name.
fn name_ok(n: &str) -> bool { !n.is_empty() && !n.starts_with('-') && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) }

/// Enter: starts or stops the container; for WSL, opens the distro in a terminal or shuts it down.
pub fn toggle(code: &str) {
    if crate::sys::demo() { return; }
    let Some((kind, rest)) = code.split_once(':') else { return };
    let Some((n, running_flag)) = rest.rsplit_once('|') else { return };
    if !name_ok(n) { return; }
    let running = running_flag == "1";
    let n = n.to_string();
    match kind {
        "docker" => { std::thread::spawn(move || {
            let ok = run_output("docker", &[if running { "stop" } else { "start" }, &n], 60).is_some();
            let msg = match (ok, running) { (true, true) => crate::i18n::tf("{} parado", &[&n]), (true, false) => crate::i18n::tf("{} en marcha", &[&n]), _ => crate::i18n::tf("Docker no pudo con {}", &[&n]) };
            crate::live::note("\u{E7B8}", &msg);
        }); }
        "wsl" if running => { std::thread::spawn(move || { let _ = run_output("wsl.exe", &["--terminate", &n], 30); crate::live::note("\u{E756}", &crate::i18n::tf("{} parado", &[&n])); }); }
        "wsl" => {
            if std::process::Command::new("wt.exe").args(["wsl.exe", "-d", &n]).spawn().is_err() {
                let _ = std::process::Command::new("wsl.exe").args(["-d", &n]).spawn();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses() {
        let d = super::parse_docker("web|running|Up 5 minutes\ndb|exited|Exited (0) 2 days ago\n\n");
        assert_eq!(d.len(), 2);
        assert!(d[0].running && !d[1].running);
        let w = super::parse_wsl("  NAME      STATE           VERSION\r\n* Ubuntu    Stopped         2\r\n  Debian    Running         2\r\n");
        assert_eq!(w.iter().map(|c| (c.name.as_str(), c.running)).collect::<Vec<_>>(), vec![("Ubuntu", false), ("Debian", true)]);
        assert!(super::name_ok("Ubuntu-22.04") && !super::name_ok("-rm") && !super::name_ok("a b") && !super::name_ok("x&y"));
    }

    /// Real system: only lists, never starts anything.
    #[test]
    #[ignore]
    fn real_lists() { eprintln!("docker {:?}\nwsl {:?}", super::docker(), super::wsl()); }
}
