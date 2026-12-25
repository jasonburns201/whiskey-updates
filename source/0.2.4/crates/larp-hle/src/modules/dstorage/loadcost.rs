//! Where the loading threads' time goes, for a release build. Our own
//! change: with `LARP_STAGE_TIMES=1` every read's time is split by what the
//! thread was doing, both as time passed and as processor time the thread
//! really got (`QueryThreadCycleTime`), and logged every five seconds.
//! Without it nothing is measured.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::stats::{Phase, Served};
use super::{BCPACK, Request, ZLIB};

/// The five phases of `stats`, and the rest of a read (looking things up,
/// handing the data over).
const PARTS: usize = 6;
const REST: usize = 5;
const NAMES: [&str; PARTS] = ["read", "inflate", "unpack", "write", "store", "rest"];
/// Not packed, zlib, BCPack, both.
const KINDS: usize = 4;
const KIND_NAMES: [&str; KINDS] = ["plain", "zlib", "bcpack", "zlib+bcpack"];

static PASSED: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];
static WORKED: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];
/// How often each part was begun: with the reads, how many were served
/// without unpacking anything.
static BEGUN: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];
static READS: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static BYTES: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static STORED: AtomicU64 = AtomicU64::new(0);
static STORED_BYTES: AtomicU64 = AtomicU64::new(0);
/// When the last report was, on both clocks.
static LOGGED: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

thread_local! {
    /// What this thread is doing, and both clocks when it began.
    static NOW: Cell<Option<(usize, u64, u64)>> = const { Cell::new(None) };
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_STAGE_TIMES").is_ok_and(|v| v.trim() == "1"))
}

/// Time passed and this thread's processor time, both in clock ticks of the
/// processor.
fn clocks() -> (u64, u64) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, cycles: *mut u64) -> i32;
    }
    let mut worked = 0;
    // SAFETY: the pseudo handle of this thread and a place for one number.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut worked) };
    // SAFETY: every x86-64 processor has it.
    (unsafe { std::arch::x86_64::_rdtsc() }, worked)
}

/// Charges the stretch since the last call to what the thread was doing, and
/// starts the next one. Returns what it was doing.
fn turn(next: Option<usize>, clocks: (u64, u64)) -> Option<usize> {
    let was = NOW.replace(next.map(|part| (part, clocks.0, clocks.1)))?;
    PASSED[was.0].fetch_add(clocks.0.saturating_sub(was.1), Relaxed);
    WORKED[was.0].fetch_add(clocks.1.saturating_sub(was.2), Relaxed);
    Some(was.0)
}

pub(super) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
    if !on() || NOW.get().is_none() {
        return f();
    }
    BEGUN[phase as usize].fetch_add(1, Relaxed);
    let outer = turn(Some(phase as usize), clocks());
    let result = f();
    turn(outer, clocks());
    result
}

pub(super) fn started() {
    if on() {
        NOW.set(None);
        turn(Some(REST), clocks());
    }
}

pub(super) fn finished(request: &Request, served: Served) {
    if !on() {
        return;
    }
    turn(None, clocks());
    let kind = usize::from(request.options & ZLIB != 0) + 2 * usize::from(request.options & BCPACK != 0);
    let bytes = u64::from(request.destination_size);
    READS[kind].fetch_add(1, Relaxed);
    BYTES[kind].fetch_add(bytes, Relaxed);
    if matches!(served, Served::Stored) {
        STORED.fetch_add(1, Relaxed);
        STORED_BYTES.fetch_add(bytes, Relaxed);
    }
    let Ok(mut logged) = LOGGED.try_lock() else { return };
    let (now, ticks) = (Instant::now(), clocks().0);
    let (since, from) = *logged.get_or_insert((now, ticks));
    let passed = now.saturating_duration_since(since);
    if passed < Duration::from_secs(5) {
        return;
    }
    *logged = Some((now, ticks));
    let line = report(passed.as_secs_f64(), ticks.saturating_sub(from));
    tracing::info!("loading: processor threads used (threads busy or waiting): {line}");
}

/// `ticks` went by in `seconds`: a part's ticks over them is how many threads
/// it kept busy.
fn report(seconds: f64, ticks: u64) -> String {
    let take = |a: &AtomicU64| a.swap(0, Relaxed);
    let share = |a: u64| a as f64 / ticks.max(1) as f64;
    let mb = |b: u64| b as f64 / 1e6 / seconds;
    let parts: Vec<(f64, f64)> = (0..PARTS).map(|p| (share(take(&WORKED[p])), share(take(&PASSED[p])))).collect();
    let all = parts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let mut out = format!("all {:.2} ({:.2})", all.0, all.1);
    for (p, (worked, passed)) in parts.iter().enumerate() {
        let begun = take(&BEGUN[p]) as f64 / seconds;
        if *passed >= 0.005 {
            out += &format!(", {} {worked:.2} ({passed:.2})", NAMES[p]);
            if p != REST {
                out += &format!(" x{begun:.0}");
            }
        }
    }
    out += "; a second:";
    for (k, name) in KIND_NAMES.iter().enumerate() {
        let (n, b) = (take(&READS[k]), take(&BYTES[k]));
        if n != 0 {
            out += &format!(" {name} {:.0} ({:.1} MB)", n as f64 / seconds, mb(b));
        }
    }
    out + &format!("; of these kept on disk {:.0} ({:.1} MB)", take(&STORED) as f64 / seconds, mb(take(&STORED_BYTES)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_is_charged_to_what_the_thread_did() {
        // The only test that touches these sums.
        assert_eq!(turn(Some(REST), (1_000, 10)), None);
        assert_eq!(turn(Some(0), (1_100, 20)), Some(REST));
        assert_eq!(turn(Some(REST), (1_400, 25)), Some(0));
        assert_eq!(turn(None, (1_500, 125)), Some(REST));
        assert_eq!(turn(None, (9_000, 900)), None, "between two reads nothing is charged");
        BEGUN[0].fetch_add(6, Relaxed);
        READS[1].fetch_add(4, Relaxed);
        BYTES[1].fetch_add(8_000_000, Relaxed);
        assert_eq!(
            report(2.0, 1_000),
            "all 0.12 (0.50), read 0.01 (0.30) x3, rest 0.11 (0.20); a second: zlib 2 (4.0 MB); \
             of these kept on disk 0 (0.0 MB)"
        );
    }
}
