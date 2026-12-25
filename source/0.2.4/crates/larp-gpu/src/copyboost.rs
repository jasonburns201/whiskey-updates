//! Hurried copies (`LARP_COPY_BOOST`, on unless `0`). Our own change.
//!
//! The title's submitting thread waits at each submission until the bytes of
//! every upload it takes are in upload memory, and other threads copy those.
//! With every processor taken, such a thread can be put aside in the middle
//! of a copy of a few microseconds, behind the title's other threads, and the
//! frame then waits milliseconds for it. So when the submitting thread has to
//! wait, the threads still copying are raised above the rest until they have
//! finished: the wait lasts as long as the copies do.
//!
//! By Jason and Claude, on VODKA by SKUZA and contributors (GPL-3.0-or-later).

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

const SLOTS: usize = 192;
/// Above every thread of the title's but its time-critical ones.
const HURRIED: i32 = 2;

/// What a thread's slot says ([`Slot::state`]).
const FREE: u32 = 0;
const IDLE: u32 = 1;
const COPYING: u32 = 2;
/// The submitting thread has the slot for a moment.
const HELD: u32 = 3;
const RAISED: u32 = 4;

struct Slot {
    state: AtomicU32,
    /// The thread's handle, and its priority before it was raised.
    thread: AtomicUsize,
    was: AtomicI32,
}

static TABLE: [Slot; SLOTS] =
    [const { Slot { state: AtomicU32::new(FREE), thread: AtomicUsize::new(0), was: AtomicI32::new(0) } }; SLOTS];
/// Slots ever used: only those are looked at.
static USED: AtomicUsize = AtomicUsize::new(0);
/// Waits that found threads copying, and the threads raised.
static COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("LARP_COPY_BOOST").ok();
        let on = !asked.as_deref().map(str::trim).is_some_and(|v| ["0", "off", "false", "no"].iter().any(|s| v.eq_ignore_ascii_case(s)));
        tracing::info!(on, "hurried copies: threads a submission waits for are raised while they copy (LARP_COPY_BOOST)");
        on
    })
}

/// This thread's slot, given back when the thread ends.
struct Own {
    slot: Option<&'static Slot>,
    depth: std::cell::Cell<u32>,
}

impl Own {
    fn new() -> Own {
        let slot = TABLE.iter().enumerate().find_map(|(i, slot)| {
            slot.state.compare_exchange(FREE, HELD, Ordering::AcqRel, Ordering::Relaxed).ok()?;
            let thread = threads::open();
            slot.thread.store(thread, Ordering::Relaxed);
            slot.state.store(if thread == 0 { FREE } else { IDLE }, Ordering::Release);
            USED.fetch_max(i + 1, Ordering::AcqRel);
            (thread != 0).then_some(slot)
        });
        Own { slot, depth: std::cell::Cell::new(0) }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        if let Some(slot) = self.slot {
            // Nobody holds or raises an idle slot, so the handle is not in use.
            threads::close(slot.thread.swap(0, Ordering::Relaxed));
            slot.state.store(FREE, Ordering::Release);
        }
    }
}

thread_local!(static OWN: Own = Own::new());

/// This thread copies bytes a submission may wait for, until this goes.
#[must_use]
pub(crate) struct Copying(Option<&'static Slot>);

pub(crate) fn copying() -> Copying {
    if !on() {
        return Copying(None);
    }
    // (None while the thread is ending.)
    Copying(OWN.try_with(|own| {
        let slot = own.slot?;
        let depth = own.depth.get();
        own.depth.set(depth + 1);
        if depth == 0 {
            slot.state.store(COPYING, Ordering::Release);
        }
        Some(slot)
    }).ok().flatten())
}

impl Drop for Copying {
    fn drop(&mut self) {
        let Some(slot) = self.0 else { return };
        let last = OWN.try_with(|own| {
            own.depth.set(own.depth.get() - 1);
            own.depth.get() == 0
        });
        if last.unwrap_or(true) {
            finish(slot, threads::set);
        }
    }
}

/// The thread of `slot` has copied its bytes: its own priority again, if it
/// was raised meanwhile.
fn finish(slot: &Slot, set: impl Fn(usize, i32)) {
    loop {
        match slot.state.compare_exchange(COPYING, IDLE, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return,
            Err(RAISED) => {
                set(slot.thread.load(Ordering::Relaxed), slot.was.load(Ordering::Relaxed));
                slot.state.store(IDLE, Ordering::Release);
                return;
            }
            // Being raised right now: two calls.
            Err(_) => std::hint::spin_loop(),
        }
    }
}

/// The calling thread has to wait for bytes: whoever copies is raised.
#[cold]
pub(crate) fn hurry() {
    if !on() {
        return;
    }
    let raised = raise(&TABLE[..USED.load(Ordering::Acquire).min(SLOTS)], threads::get, threads::set);
    if raised != 0 {
        COUNTS[0].fetch_add(1, Ordering::Relaxed);
        COUNTS[1].fetch_add(raised, Ordering::Relaxed);
    }
}

fn raise(slots: &[Slot], get: impl Fn(usize) -> i32, set: impl Fn(usize, i32)) -> u64 {
    let mut raised = 0;
    for slot in slots {
        if slot.state.compare_exchange(COPYING, HELD, Ordering::AcqRel, Ordering::Relaxed).is_err() {
            continue;
        }
        let thread = slot.thread.load(Ordering::Relaxed);
        let was = get(thread);
        // (A failed query is a large number.)
        if was < HURRIED {
            slot.was.store(was, Ordering::Relaxed);
            set(thread, HURRIED);
            raised += 1;
            slot.state.store(RAISED, Ordering::Release);
        } else {
            slot.state.store(COPYING, Ordering::Release);
        }
    }
    raised
}

/// Waits that raised threads, and those threads, since the last call.
pub(crate) fn counts() -> [u64; 2] {
    COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed))
}

mod threads {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThreadId, GetThreadPriority, OpenThread, SetThreadPriority, THREAD_QUERY_LIMITED_INFORMATION,
        THREAD_SET_LIMITED_INFORMATION,
    };

    /// A handle of the calling thread for others; 0 if there is none.
    pub(super) fn open() -> usize {
        // SAFETY: opens the calling thread by its own id.
        unsafe {
            OpenThread(THREAD_SET_LIMITED_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION, 0, GetCurrentThreadId()) as usize
        }
    }

    pub(super) fn close(thread: usize) {
        if thread != 0 {
            // SAFETY: a handle from `open`, closed once.
            unsafe { CloseHandle(thread as _) };
        }
    }

    pub(super) fn get(thread: usize) -> i32 {
        // SAFETY: a handle from `open`, open while its slot is held.
        unsafe { GetThreadPriority(thread as _) }
    }

    pub(super) fn set(thread: usize, priority: i32) {
        // SAFETY: as in `get`, or the calling thread's own.
        unsafe { SetThreadPriority(thread as _, priority) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn slot(state: u32, thread: usize) -> Slot {
        Slot { state: AtomicU32::new(state), thread: AtomicUsize::new(thread), was: AtomicI32::new(0) }
    }

    #[test]
    fn only_copying_threads_below_are_raised_and_each_is_put_back() {
        let priorities = RefCell::new(vec![0, 1, -1, 15, 0]);
        let get = |t: usize| priorities.borrow()[t];
        let set = |t: usize, p: i32| priorities.borrow_mut()[t] = p;
        let slots = [slot(IDLE, 0), slot(COPYING, 1), slot(COPYING, 2), slot(COPYING, 3), slot(FREE, 4)];
        assert_eq!(raise(&slots, get, set), 2);
        assert_eq!(*priorities.borrow(), [0, 2, 2, 15, 0]);
        // Raised once.
        assert_eq!(raise(&slots, get, set), 0);
        for s in &slots[1..4] {
            finish(s, set);
            assert_eq!(s.state.load(Ordering::Relaxed), IDLE);
        }
        assert_eq!(*priorities.borrow(), [0, 1, -1, 15, 0]);
        assert_eq!(raise(&slots, get, set), 0);
    }

    #[test]
    fn copies_inside_copies_end_with_the_outer_one() {
        let outer = copying();
        let slot = outer.0.expect("a slot");
        drop(copying());
        assert_eq!(slot.state.load(Ordering::Relaxed), COPYING);
        drop(outer);
        assert_eq!(slot.state.load(Ordering::Relaxed), IDLE);
    }
}
