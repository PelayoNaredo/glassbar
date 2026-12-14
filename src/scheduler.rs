//! One thread for the light periodic jobs (calendar, scripts, automations, timers, snippets, updates).
//! Each job returns how long until it wants to run again; `poke` runs one right away.
//! Jobs must be quick: anything slow (network, running a script) goes to its own short-lived thread.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

struct Job { name: &'static str, run: fn() -> Duration, next: Instant }

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static WAKE: Condvar = Condvar::new();

/// Registers `run`, first called after `first`. Starts the thread with the first job.
pub fn add(name: &'static str, first: Duration, run: fn() -> Duration) {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let start = jobs.is_empty();
    jobs.push(Job { name, run, next: Instant::now() + first });
    drop(jobs);
    if start { let _ = std::thread::Builder::new().name("planificador".into()).spawn(worker); } else { WAKE.notify_one(); }
}

/// Runs the job `name` as soon as possible (something it depends on changed).
pub fn poke(name: &str) {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    for j in jobs.iter_mut().filter(|j| j.name == name) { j.next = now; }
    drop(jobs);
    WAKE.notify_one();
}

/// Indexes of the jobs due at `now`, and how long to wait for the next one when none is.
fn plan(nexts: &[Instant], now: Instant) -> (Vec<usize>, Duration) {
    let due: Vec<usize> = nexts.iter().enumerate().filter(|(_, t)| **t <= now).map(|(i, _)| i).collect();
    let wait = nexts.iter().map(|t| t.saturating_duration_since(now)).min().unwrap_or(Duration::from_secs(3600));
    (due, wait)
}

fn worker() {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let now = Instant::now();
        let (due, wait) = plan(&jobs.iter().map(|j| j.next).collect::<Vec<_>>(), now);
        if due.is_empty() {
            jobs = WAKE.wait_timeout(jobs, wait).unwrap_or_else(|e| e.into_inner()).0;
            continue;
        }
        for i in due {
            let (name, run) = (jobs[i].name, jobs[i].run);
            // Not run again by a stale `next` while it runs; a poke during the run still wins
            jobs[i].next = now + Duration::from_secs(3600);
            drop(jobs);
            let after = run();
            jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(j) = jobs.iter_mut().find(|j| j.name == name) {
                if j.next >= now + Duration::from_secs(3600) { j.next = Instant::now() + after; }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_picks_due_jobs_and_shortest_wait() {
        let now = Instant::now();
        let s = Duration::from_secs;
        let (due, wait) = plan(&[now + s(5), now, now + s(2)], now);
        assert_eq!(due, vec![1]);
        assert_eq!(wait, Duration::ZERO);
        let (due, wait) = plan(&[now + s(5), now + s(2)], now);
        assert!(due.is_empty());
        assert_eq!(wait, s(2));
        assert_eq!(plan(&[], now).1, s(3600));
    }
}
