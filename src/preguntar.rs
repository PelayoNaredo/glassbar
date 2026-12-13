//! Preguntar a la IA desde el buscador con el asistente que haya instalado («preguntar cómo…»):
//! abre una terminal con Claude Code, Codex, Gemini CLI u Ollama y la pregunta ya escrita.
//! La pregunta va en un archivo temporal que PowerShell lee: nunca se interpreta como órdenes.

/// (orden, nombre visible). Ollama necesita un modelo: el primero que tenga descargado.
pub const ASISTENTES: [(&str, &str); 4] = [("claude", "Claude Code"), ("codex", "Codex"), ("gemini", "Gemini CLI"), ("ollama", "Ollama")];

/// ¿Está esa orden en el PATH? (.exe, .cmd o .ps1)
pub fn en_path(orden: &str) -> bool {
    let Some(p) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&p).any(|d| ["exe", "cmd", "ps1"].iter().any(|x| d.join(format!("{orden}.{x}")).is_file()))
}

/// Los instalados (se mira cada vez: es barato y así sale el que se acaba de instalar).
pub fn instalados() -> Vec<(&'static str, &'static str)> {
    if crate::sys::demo() { return vec![ASISTENTES[0]]; }
    ASISTENTES.iter().copied().filter(|(o, _)| en_path(o)).collect()
}

/// «preguntar X», «ask X», «ia X» → X.
pub fn consulta(q: &str) -> Option<String> {
    let l = q.trim();
    let low = l.to_lowercase();
    ["preguntar ", "pregunta ", "ask ", "ia ", "ai "].iter().find_map(|p| low.starts_with(p).then(|| l[p.len()..].trim().to_string())).filter(|r| !r.is_empty())
}

/// La línea de PowerShell: lee la pregunta del archivo y se la pasa al asistente como un solo argumento.
pub fn orden_ps(asistente: &str, archivo: &str) -> String {
    let a = archivo.replace('\'', "''");
    let leer = format!("(Get-Content -Raw -Encoding UTF8 -LiteralPath '{a}')");
    match asistente {
        "ollama" => format!("$m = (ollama list | Select-Object -Skip 1 | Select-Object -First 1) -split '\\s+' | Select-Object -First 1; if ($m) {{ ollama run $m {leer} }} else {{ 'Ollama no tiene modelos: ollama pull llama3.2' }}"),
        "codex" | "claude" | "gemini" => format!("{asistente} {leer}"),
        _ => String::new(),
    }
}

pub fn preguntar(asistente: &str, pregunta: &str) {
    if !ASISTENTES.iter().any(|a| a.0 == asistente) { return; }
    let dir = std::env::temp_dir().join("glassbar");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join(format!("pregunta_{}.txt", std::process::id()));
    if std::fs::write(&f, pregunta).is_err() { return; }
    let ps = orden_ps(asistente, &f.to_string_lossy());
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    // Windows Terminal si está; si no, la consola de siempre
    let wt = std::process::Command::new("wt.exe").args(["-d", &home, "powershell.exe", "-NoExit", "-NoProfile", "-Command", &ps]).spawn();
    if wt.is_err() {
        let _ = std::process::Command::new("powershell.exe").current_dir(&home).args(["-NoExit", "-NoProfile", "-Command", &ps]).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pregunta_y_orden() {
        assert_eq!(consulta("Preguntar qué es Rust?").as_deref(), Some("qué es Rust?"));
        assert_eq!(consulta("ask   how"), Some("how".into()));
        assert!(consulta("preguntas").is_none() && consulta("ia").is_none());
        let o = orden_ps("claude", "C:\\T\\it's.txt");
        assert_eq!(o, "claude (Get-Content -Raw -Encoding UTF8 -LiteralPath 'C:\\T\\it''s.txt')");
        assert!(orden_ps("ollama", "x").contains("ollama run $m"));
        assert!(orden_ps("rm", "x").is_empty());
    }
}
