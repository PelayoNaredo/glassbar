//! Contenedores de Docker y distribuciones de WSL en el buscador («docker», «wsl»): estado, arrancar y
//! parar. Docker solo si su CLI está en el PATH; WSL con `wsl -l -v` (que no arranca ninguna máquina).

use std::os::windows::process::CommandExt;
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct Cosa { pub nombre: String, pub en_marcha: bool, pub estado: String }

/// `docker ps -a --format "{{.Names}}|{{.State}}|{{.Status}}"`
pub fn docker_de(texto: &str) -> Vec<Cosa> {
    texto.lines().filter_map(|l| {
        let mut p = l.trim().splitn(3, '|');
        let (n, st, s) = (p.next()?, p.next()?, p.next().unwrap_or(""));
        (!n.is_empty()).then(|| Cosa { nombre: n.into(), en_marcha: st == "running", estado: s.into() })
    }).collect()
}

/// `wsl -l -v` (en UTF-16): «* Ubuntu    Running   2».
pub fn wsl_de(texto: &str) -> Vec<Cosa> {
    texto.lines().skip(1).filter_map(|l| {
        let l = l.trim().trim_start_matches('*').trim();
        let mut c = l.split_whitespace();
        let (n, st) = (c.next()?, c.next()?);
        Some(Cosa { nombre: n.into(), en_marcha: st.eq_ignore_ascii_case("running"), estado: st.into() })
    }).collect()
}

fn salida(prog: &str, args: &[&str]) -> Option<Vec<u8>> {
    let o = std::process::Command::new(prog).args(args).creation_flags(NO_WINDOW).output().ok()?;
    o.status.success().then_some(o.stdout)
}

pub fn docker() -> Option<Vec<Cosa>> {
    if crate::sys::demo() { return Some(vec![Cosa { nombre: "postgres".into(), en_marcha: true, estado: "Up 2 hours".into() }, Cosa { nombre: "redis".into(), en_marcha: false, estado: "Exited (0) 3 days ago".into() }]); }
    if !crate::preguntar::en_path("docker") { return None; }
    Some(docker_de(&String::from_utf8_lossy(&salida("docker", &["ps", "-a", "--format", "{{.Names}}|{{.State}}|{{.Status}}"])?)))
}

pub fn wsl() -> Option<Vec<Cosa>> {
    if crate::sys::demo() { return Some(vec![Cosa { nombre: "Ubuntu".into(), en_marcha: false, estado: "Stopped".into() }]); }
    let b = salida("wsl.exe", &["-l", "-v"])?;
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(wsl_de(&String::from_utf16_lossy(&u).replace('\0', "")))
}

/// Nombres que se pasan a docker y wsl: solo lo que esas herramientas permiten en un nombre.
fn nombre_ok(n: &str) -> bool { !n.is_empty() && !n.starts_with('-') && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) }

/// Intro: arranca o para el contenedor; con WSL, abre la distribución en una terminal o la apaga.
pub fn alternar(codigo: &str) {
    if crate::sys::demo() { return; }
    let Some((tipo, resto)) = codigo.split_once(':') else { return };
    let Some((n, marcha)) = resto.rsplit_once('|') else { return };
    if !nombre_ok(n) { return; }
    let en_marcha = marcha == "1";
    let n = n.to_string();
    match tipo {
        "docker" => { std::thread::spawn(move || {
            let ok = salida("docker", &[if en_marcha { "stop" } else { "start" }, &n]).is_some();
            let msg = match (ok, en_marcha) { (true, true) => crate::i18n::tf("{} parado", &[&n]), (true, false) => crate::i18n::tf("{} en marcha", &[&n]), _ => crate::i18n::tf("Docker no pudo con {}", &[&n]) };
            crate::live::nota("\u{E7B8}", &msg);
        }); }
        "wsl" if en_marcha => { let _ = salida("wsl.exe", &["--terminate", &n]); crate::live::nota("\u{E756}", &crate::i18n::tf("{} parado", &[&n])); }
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
    fn analiza() {
        let d = super::docker_de("web|running|Up 5 minutes\ndb|exited|Exited (0) 2 days ago\n\n");
        assert_eq!(d.len(), 2);
        assert!(d[0].en_marcha && !d[1].en_marcha);
        let w = super::wsl_de("  NAME      STATE           VERSION\r\n* Ubuntu    Stopped         2\r\n  Debian    Running         2\r\n");
        assert_eq!(w.iter().map(|c| (c.nombre.as_str(), c.en_marcha)).collect::<Vec<_>>(), vec![("Ubuntu", false), ("Debian", true)]);
        assert!(super::nombre_ok("Ubuntu-22.04") && !super::nombre_ok("-rm") && !super::nombre_ok("a b") && !super::nombre_ok("x&y"));
    }

    /// Real: solo lista (no arranca nada).
    #[test]
    #[ignore]
    fn listas_reales() { eprintln!("docker {:?}\nwsl {:?}", super::docker(), super::wsl()); }
}
