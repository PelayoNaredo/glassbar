//! Running processes in a single system call, shared by everything that watches them (assistants, Phone
//! Link, the System widget). With 400 processes a ToolHelp snapshot costs about 8 ms, the list with CPU
//! times 4 ms (Windows walks every thread) and the basic list 0.03 ms.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `cpu`: kernel + user time so far, in 100 ns units (0 in `list`, which doesn't ask for it).
#[derive(Clone, Debug)]
pub(crate) struct Proc { pub pid: u32, pub ppid: u32, pub name: String, pub cpu: u64 }

#[link(name = "ntdll")]
unsafe extern "system" { fn NtQuerySystemInformation(class: u32, buf: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32; }

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
/// Only in recent Windows 11 versions; the others use the full list.
const SYSTEM_BASIC_PROCESS_INFORMATION: u32 = 252;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

/// Start of SYSTEM_PROCESS_INFORMATION on 64-bit Windows (its thread list follows; not read).
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    next: u32,
    threads: u32,
    _a: [u64; 4],
    user: i64,
    kernel: i64,
    name_len: u16,
    name_max: u16,
    name: *const u16,
    priority: i32,
    pid: usize,
    ppid: usize,
}

/// SYSTEM_BASICPROCESS_INFORMATION on 64-bit Windows.
#[repr(C)]
#[derive(Clone, Copy)]
struct Basic { next: u32, pid: usize, ppid: usize, seq: u64, name_len: u16, name_max: u16, name: *const u16 }

static LAST: Mutex<Option<(Instant, Arc<Vec<Proc>>)>> = Mutex::new(None);

/// The process list without CPU times, at most `max_age` old (empty if Windows refuses).
pub(crate) fn list(max_age: Duration) -> Arc<Vec<Proc>> {
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, v)) = g.as_ref() { if t.elapsed() <= max_age { return v.clone(); } }
    let v = Arc::new(read(true).or_else(|| read(false)).unwrap_or_default());
    *g = Some((Instant::now(), v.clone()));
    v
}

/// The process list with CPU times, read now.
pub(crate) fn with_cpu() -> Vec<Proc> { read(false).unwrap_or_default() }

fn read(basic: bool) -> Option<Vec<Proc>> {
    let class = if basic { SYSTEM_BASIC_PROCESS_INFORMATION } else { SYSTEM_PROCESS_INFORMATION };
    // u64 so the entries are aligned
    let mut want = if basic { 64 * 1024usize } else { 768 * 1024 };
    for _ in 0..6 {
        let mut buf: Vec<u64> = Vec::with_capacity(want / 8);
        let mut ret = 0u32;
        let st = unsafe { NtQuerySystemInformation(class, buf.as_mut_ptr() as _, (buf.capacity() * 8) as u32, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH { want = (want * 2).max(ret as usize + 64 * 1024); continue; }
        if st != 0 { return None; }
        let (base, len) = (buf.as_ptr() as *const u8, (ret as usize).min(buf.capacity() * 8));
        return Some(unsafe {
            if basic { parse(base, len, |e: &Basic| (e.next, e.name_len, e.name, e.pid, e.ppid, 0)) }
            else { parse(base, len, |e: &Entry| (e.next, e.name_len, e.name, e.pid, e.ppid, (e.user.max(0) + e.kernel.max(0)) as u64)) }
        });
    }
    None
}

/// Walks the `len` bytes Windows wrote at `base`. `get`: an entry's next, name length (bytes), name, pid, ppid and CPU.
unsafe fn parse<E: Copy>(base: *const u8, len: usize, get: impl Fn(&E) -> (u32, u16, *const u16, usize, usize, u64)) -> Vec<Proc> {
    let mut out = Vec::with_capacity(512);
    let mut at = 0usize;
    while at + size_of::<E>() <= len {
        let (next, bytes, text, pid, ppid, cpu) = get(&unsafe { (base.add(at) as *const E).read_unaligned() });
        // The name lives in the same buffer; anything else is not followed
        let (n, start) = ((bytes / 2) as usize, text as usize);
        let inside = start >= base as usize && start + n * 2 <= base as usize + len;
        let name = if n > 0 && inside { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, n) }) } else { String::new() };
        out.push(Proc { pid: pid as u32, ppid: ppid as u32, name, cpu });
        if next == 0 { break; }
        at += next as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_this_process() {
        assert_eq!((size_of::<Entry>(), size_of::<Basic>()), (96, 48));
        let v = read(false).expect("process list");
        let me = v.iter().find(|p| p.pid == std::process::id()).expect("own process");
        let exe = std::env::current_exe().unwrap();
        assert_eq!(me.name.to_lowercase(), exe.file_name().unwrap().to_string_lossy().to_lowercase());
        assert!(v.iter().any(|p| p.pid == me.ppid), "the parent (cargo) is alive");
        // The basic list (where Windows has it) says the same
        if let Some(b) = read(true) {
            let x = b.iter().find(|p| p.pid == me.pid).expect("own process in the basic list");
            assert_eq!((x.ppid, &x.name), (me.ppid, &me.name));
            assert!(b.len().abs_diff(v.len()) < 40, "{} vs {}", b.len(), v.len());
        }
        // Its CPU time matches what GetProcessTimes says
        use windows::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};
        let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut x, &mut k, &mut u).unwrap(); }
        let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        let now = f(k) + f(u);
        assert!(me.cpu <= now + 10_000_000 && now < me.cpu + 50_000_000, "{} vs {now}", me.cpu);
    }

    #[test]
    fn shares_a_recent_list() {
        let a = list(Duration::ZERO);
        let b = list(Duration::from_secs(60));
        assert!(!a.is_empty() && !b.is_empty());
        assert!(b.iter().any(|p| p.pid == std::process::id()));
    }

    /// Real cost: `cargo test --release -- --ignored procs_cost --nocapture`
    #[test]
    #[ignore]
    fn procs_cost() {
        for basic in [true, false] {
            let t = Instant::now();
            for _ in 0..50 { read(basic); }
            println!("basic {basic}: {} processes, {:?} each", read(basic).map_or(0, |v| v.len()), t.elapsed() / 50);
        }
    }
}
