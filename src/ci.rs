//! GitHub Actions: the latest run of one public repo (`ci_repo = owner/name`), via the keyless API
//! (60 requests/hour). Polls every minute while a run is active, every 5 otherwise.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::sys;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Run {
    pub id: u64,
    /// Workflow name ("CI") and branch ("main")
    pub name: String,
    pub branch: String,
    /// queued, in_progress, completed…
    pub status: String,
    /// success, failure, cancelled… (empty until finished)
    pub conclusion: String,
    pub url: String,
}

impl Run {
    pub fn running(&self) -> bool { self.status != "completed" }
    pub fn succeeded(&self) -> bool { self.conclusion == "success" }
}

pub static LAST: Mutex<Option<Run>> = Mutex::new(None);
/// Text of the last notice ("CI · main").
pub static NOTE: Mutex<String> = Mutex::new(String::new());
static WAKE: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn repo() -> Option<String> { sys::config_value("ci_repo").map(|s| s.trim().to_string()).filter(|s| valid(s)) }

/// "owner/name" with GitHub-allowed characters.
pub fn valid(s: &str) -> bool {
    let mut p = s.split('/');
    let ok = |x: Option<&str>| x.is_some_and(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)));
    ok(p.next()) && ok(p.next()) && p.next().is_none()
}

pub fn set_repo(r: Option<&str>) {
    match r { Some(r) => sys::set_config_value("ci_repo", r), None => sys::remove_config_value("ci_repo") }
    *LAST.lock().unwrap() = None;
    WAKE.store(true, Ordering::Relaxed);
    start();
    crate::repaint_bars();
}

/// The most recent run in a `/actions/runs` response.
pub fn parse(json: &str) -> Option<Run> {
    let i = json.find("\"workflow_runs\"")?;
    let list = &json[i..];
    let obj = crate::updater::objects(&list[list.find('[')?..]).into_iter().next()?;
    let c = crate::updater::fields(obj);
    let v = |k: &str| c.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).filter(|v| v != "null").unwrap_or_default();
    Some(Run { id: v("id").parse().ok()?, name: v("name"), branch: v("head_branch"), status: v("status"), conclusion: v("conclusion"), url: v("html_url") })
}

/// Starts the polling thread once (without a repo it idles until one is chosen).
pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| { sys::background(); loop {
        // Game mode: no network while something is fullscreen
        if crate::fullscreen() { std::thread::sleep(std::time::Duration::from_secs(30)); continue; }
        let wait = if let Some(r) = repo() {
            let new = if sys::demo() {
                Some(Run { id: 1, name: "CI".into(), branch: "main".into(), status: "completed".into(), conclusion: "success".into(), url: format!("https://github.com/{r}/actions") })
            } else {
                crate::net::get(&format!("https://api.github.com/repos/{r}/actions/runs?per_page=1")).and_then(|b| parse(&String::from_utf8_lossy(&b)))
            };
            let before = std::mem::replace(&mut *LAST.lock().unwrap(), new.clone());
            // A run we saw in progress just finished: announce it on the island
            if let (Some(a), Some(n)) = (&before, &new) {
                if a.id == n.id && a.running() && !n.running() {
                    *NOTE.lock().unwrap() = format!("{} · {}", n.name, n.branch);
                    crate::live::show(crate::live::Hud::Ci(n.succeeded()), 5000);
                }
            }
            if before != new { crate::repaint_bars(); }
            if new.as_ref().is_some_and(Run::running) { 60 } else { 300 }
        } else { 300 };
        // Sleep in 1 s slices so choosing another repo wakes it
        for _ in 0..wait {
            std::thread::sleep(Duration::from_secs(1));
            if WAKE.swap(false, Ordering::Relaxed) { break; }
        }
    } });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_run() {
        let j = r#"{"total_count":2,"workflow_runs":[{"id":123,"name":"CI","head_branch":"main","status":"in_progress","conclusion":null,"html_url":"https://github.com/a/b/actions/runs/123","actor":{"login":"x"}},{"id":122,"name":"CI"}]}"#;
        let r = parse(j).unwrap();
        assert_eq!((r.id, r.name.as_str(), r.branch.as_str()), (123, "CI", "main"));
        assert!(r.running() && !r.succeeded() && r.conclusion.is_empty());
        assert!(parse(r#"{"total_count":0,"workflow_runs":[]}"#).is_none());
        assert!(valid("PelayoNaredo/glassbar") && !valid("a/b/c") && !valid("a b/c") && !valid("/x"));
    }
}

#[cfg(test)]
mod real {
    /// Live request against a public repo: `cargo test -- --ignored live_ci --nocapture`.
    #[test]
    #[ignore]
    fn live_ci() {
        let b = crate::net::get("https://api.github.com/repos/rust-lang/rustlings/actions/runs?per_page=1").expect("no response");
        println!("{:?}", super::parse(&String::from_utf8_lossy(&b)));
    }
}
