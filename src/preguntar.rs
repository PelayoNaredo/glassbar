//! Preguntar a la IA desde el buscador con el asistente que haya instalado («preguntar cómo…»):
//! abre una terminal con Claude Code, Codex, Gemini CLI, Copilot CLI, Aider, Cursor Agent u Ollama y la
//! pregunta ya escrita. «ollama» enseña además los modelos cargados y cuánta memoria de vídeo ocupan.
//! La pregunta va en un archivo temporal que PowerShell lee: nunca se interpreta como órdenes.

/// (orden, nombre visible). Ollama necesita un modelo: el primero que tenga descargado.
pub const ASISTENTES: [(&str, &str); 7] = [("claude", "Claude Code"), ("codex", "Codex"), ("gemini", "Gemini CLI"), ("copilot", "Copilot CLI"),
    ("cursor-agent", "Cursor Agent"), ("aider", "Aider"), ("ollama", "Ollama")];

/// Modelos que Ollama tiene cargados: (nombre, bytes en la GPU, bytes en total). None si no está en marcha.
pub fn ollama_cargados() -> Option<Vec<(String, u64, u64)>> {
    if crate::sys::demo() { return Some(vec![("llama3.2:3b".into(), 2_900 << 20, 3_100 << 20)]); }
    let b = crate::net::get("http://127.0.0.1:11434/api/ps")?;
    Some(modelos_ps(&String::from_utf8_lossy(&b)))
}

pub fn modelos_ps(json: &str) -> Vec<(String, u64, u64)> {
    let Some(i) = json.find("\"models\"") else { return Vec::new() };
    let num = |o: &str, k: &str| o.find(&format!("\"{k}\"")).and_then(|p| o[p + k.len() + 2..].trim_start().strip_prefix(':')).map(|r| r.trim_start().chars().take_while(char::is_ascii_digit).collect::<String>()).and_then(|s| s.parse().ok()).unwrap_or(0u64);
    crate::deskdata::json_objects(&json[i..]).into_iter().filter_map(|o| Some((crate::deskdata::jstr(o, "name")?, num(o, "size_vram"), num(o, "size")))).collect()
}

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
        "codex" | "claude" | "gemini" | "cursor-agent" => format!("{asistente} {leer}"),
        // Copilot y Aider: la pregunta con su opción (sin ella, Copilot no la toma como primer mensaje)
        "copilot" => format!("copilot -i {leer}"),
        "aider" => format!("aider --message {leer}"),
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
        assert!(orden_ps("copilot", "x").starts_with("copilot -i ("));
        let ps = r#"{"models":[{"name":"llama3.2:3b","model":"llama3.2:3b","size":3253706752,"digest":"a","details":{"format":"gguf","families":["llama"]},"expires_at":"2026-12-13T10:00:00Z","size_vram":3053706752}]}"#;
        assert_eq!(modelos_ps(ps), vec![("llama3.2:3b".to_string(), 3053706752, 3253706752)]);
        assert!(modelos_ps(r#"{"models":[]}"#).is_empty());
        assert!(orden_ps("rm", "x").is_empty());
    }
}
