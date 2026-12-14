//! Ask an installed AI assistant from search («preguntar …»): opens a terminal with the question typed.
//! The question goes through a temp file that PowerShell reads, so it is never parsed as commands.

/// (command, display name). Ollama needs a model: the first one downloaded is used.
pub const ASSISTANTS: [(&str, &str); 7] = [("claude", "Claude Code"), ("codex", "Codex"), ("gemini", "Gemini CLI"), ("copilot", "Copilot CLI"),
    ("cursor-agent", "Cursor Agent"), ("aider", "Aider"), ("ollama", "Ollama")];

/// Models Ollama has loaded: (name, bytes on GPU, total bytes). None if Ollama is not running.
pub fn ollama_loaded() -> Option<Vec<(String, u64, u64)>> {
    if crate::sys::demo() { return Some(vec![("llama3.2:3b".into(), 2_900 << 20, 3_100 << 20)]); }
    let b = crate::net::get("http://127.0.0.1:11434/api/ps")?;
    Some(models_ps(&String::from_utf8_lossy(&b)))
}

pub fn models_ps(json: &str) -> Vec<(String, u64, u64)> {
    let Some(i) = json.find("\"models\"") else { return Vec::new() };
    let num = |o: &str, k: &str| o.find(&format!("\"{k}\"")).and_then(|p| o[p + k.len() + 2..].trim_start().strip_prefix(':')).map(|r| r.trim_start().chars().take_while(char::is_ascii_digit).collect::<String>()).and_then(|s| s.parse().ok()).unwrap_or(0u64);
    crate::deskdata::json_objects(&json[i..]).into_iter().filter_map(|o| Some((crate::deskdata::jstr(o, "name")?, num(o, "size_vram"), num(o, "size")))).collect()
}

/// Is the command on PATH (.exe, .cmd or .ps1)?
pub fn in_path(command: &str) -> bool {
    let Some(p) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&p).any(|d| ["exe", "cmd", "ps1"].iter().any(|x| d.join(format!("{command}.{x}")).is_file()))
}

/// Checked every time: cheap, and picks up a freshly installed assistant.
pub fn installed_assistants() -> Vec<(&'static str, &'static str)> {
    if crate::sys::demo() { return vec![ASSISTANTS[0]]; }
    ASSISTANTS.iter().copied().filter(|(o, _)| in_path(o)).collect()
}

/// «preguntar X», «ask X», «ia X» → X.
pub fn query(q: &str) -> Option<String> {
    let l = q.trim();
    let low = l.to_lowercase();
    ["preguntar ", "pregunta ", "ask ", "ia ", "ai "].iter().find_map(|p| low.starts_with(p).then(|| l.get(p.len()..)).flatten().map(|r| r.trim().to_string())).filter(|r| !r.is_empty())
}

/// PowerShell line that reads the question file and passes it to the assistant as one argument.
pub fn ps_command(assistant: &str, file: &str) -> String {
    let a = file.replace('\'', "''");
    let read = format!("(Get-Content -Raw -Encoding UTF8 -LiteralPath '{a}')");
    match assistant {
        "ollama" => format!("$m = (ollama list | Select-Object -Skip 1 | Select-Object -First 1) -split '\\s+' | Select-Object -First 1; if ($m) {{ ollama run $m {read} }} else {{ 'Ollama no tiene modelos: ollama pull llama3.2' }}"),
        "codex" | "claude" | "gemini" | "cursor-agent" => format!("{assistant} {read}"),
        // Without -i, Copilot does not take the question as the first message
        "copilot" => format!("copilot -i {read}"),
        "aider" => format!("aider --message {read}"),
        _ => String::new(),
    }
}

pub fn ask(assistant: &str, question: &str) {
    if !ASSISTANTS.iter().any(|a| a.0 == assistant) { return; }
    let dir = std::env::temp_dir().join("glassbar");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join(format!("pregunta_{}.txt", std::process::id()));
    if std::fs::write(&f, question).is_err() { return; }
    let ps = ps_command(assistant, &f.to_string_lossy());
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    // Windows Terminal if available, else the classic console
    let wt = std::process::Command::new("wt.exe").args(["-d", &home, "powershell.exe", "-NoExit", "-NoProfile", "-Command", &ps]).spawn();
    if wt.is_err() {
        let _ = std::process::Command::new("powershell.exe").current_dir(&home).args(["-NoExit", "-NoProfile", "-Command", &ps]).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn question_and_command() {
        assert_eq!(query("Preguntar qué es Rust?").as_deref(), Some("qué es Rust?"));
        assert_eq!(query("ask   how"), Some("how".into()));
        assert!(query("preguntas").is_none() && query("ia").is_none());
        let o = ps_command("claude", "C:\\T\\it's.txt");
        assert_eq!(o, "claude (Get-Content -Raw -Encoding UTF8 -LiteralPath 'C:\\T\\it''s.txt')");
        assert!(ps_command("ollama", "x").contains("ollama run $m"));
        assert!(ps_command("copilot", "x").starts_with("copilot -i ("));
        let ps = r#"{"models":[{"name":"llama3.2:3b","model":"llama3.2:3b","size":3253706752,"digest":"a","details":{"format":"gguf","families":["llama"]},"expires_at":"2026-12-13T10:00:00Z","size_vram":3053706752}]}"#;
        assert_eq!(models_ps(ps), vec![("llama3.2:3b".to_string(), 3053706752, 3253706752)]);
        assert!(models_ps(r#"{"models":[]}"#).is_empty());
        assert!(ps_command("rm", "x").is_empty());
    }
}
