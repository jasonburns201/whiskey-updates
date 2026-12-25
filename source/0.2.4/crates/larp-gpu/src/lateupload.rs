//! The card waits for late copies (`LARP_LATE_COPIES`, on unless `0`). Our
//! own change.
//!
//! Every submission takes the uploads queued so far. The bytes of a few are
//! still being copied by other threads then, and the title's submitting
//! thread waited for them: about 3 ms a frame on a 6-core Zen 2, in some
//! frames none and in some twice that. Raising those threads did not help:
//! the copies are long, not put aside. But nothing on the processor needs
//! the bytes. The card does, and it is behind. So the last of those threads
//! signals a fence, every host queue waits for that before it runs lists
//! sent from then on, and the submitting thread goes on at once.
//!
//! What keeps it right:
//! - a take first waits, on the processor, for what the take before it left
//!   (it has long finished by then), so each side's values go up in order
//!   and a count is never shared by two takes;
//! - upload memory is used again only once the submission that reads it has
//!   finished on the card, which is after the fence;
//! - should a copy never end, [`watch`] lets the card go on after
//!   [`MOST`], and says so.
//!
//! By Jason and Claude, on VODKA by SKUZA and contributors (GPL-3.0-or-later).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12CommandQueue, ID3D12Fence};

const MOST: Duration = Duration::from_millis(200);

/// The fence's side, apart for the tests.
trait Fence {
    fn done(&self) -> u64;
    fn signal(&self, value: u64);
}

impl Fence for ID3D12Fence {
    fn done(&self) -> u64 {
        // SAFETY: a plain query (`u64::MAX` once the device is removed).
        unsafe { self.GetCompletedValue() }
    }

    fn signal(&self, value: u64) {
        // SAFETY: a live fence; signals from any thread are allowed.
        if let Err(error) = unsafe { self.Signal(value) } {
            tracing::error!(%error, value, "late copies: the fence could not be signalled");
        }
    }
}

/// The counts of one kind of upload's writers that a take may leave.
pub(crate) struct Side {
    /// The last value a take left for the card to wait for.
    last: AtomicU64,
    /// Counts of that take that have not reached zero, and the take itself
    /// while it looks.
    left: AtomicUsize,
}

/// Beside each count of writers: the value to signal when it reaches zero,
/// or 0.
pub(crate) type Gate = AtomicU64;

pub(crate) static OWNED: Side = Side::new();
pub(crate) static HEAP: Side = Side::new();
static SIDES: [&Side; 2] = [&OWNED, &HEAP];
static FENCES: [OnceLock<Option<ID3D12Fence>>; 2] = [const { OnceLock::new() }; 2];
/// Takes that left copies to the card, waits given to host queues, and takes
/// that had to wait on the processor after all.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("LARP_LATE_COPIES").ok();
        let off = asked.as_deref().map(str::trim).is_some_and(|v| ["0", "off", "false", "no"].iter().any(|s| v.eq_ignore_ascii_case(s)));
        let on = !off && !cfg!(test);
        tracing::info!(on, "late copies: the card waits for uploads still being copied, not the title (LARP_LATE_COPIES)");
        on
    })
}

impl Side {
    const fn new() -> Side {
        Side { last: AtomicU64::new(0), left: AtomicUsize::new(0) }
    }

    /// Leaves the writers of `counts`, which nobody enters any more, to
    /// `fence`: whether nothing has to wait for them on the processor. The
    /// caller has waited for those of the take before.
    fn leave_to<'a>(&self, fence: &impl Fence, counts: impl Iterator<Item = (&'a AtomicUsize, &'a Gate)>) -> bool {
        let last = self.last.load(SeqCst);
        // The last thread of the take before has not signalled yet, or was
        // given up on.
        if self.left.load(SeqCst) != 0 || fence.done() < last {
            return false;
        }
        let value = last + 1;
        self.left.store(1, SeqCst);
        for (count, gate) in counts {
            if count.load(SeqCst) == 0 {
                continue;
            }
            self.left.fetch_add(1, SeqCst);
            gate.store(value, SeqCst);
            // It reached zero meanwhile, and its thread saw no value there:
            // else that thread takes it off.
            if count.load(SeqCst) == 0 && gate.swap(0, SeqCst) != 0 {
                self.left.fetch_sub(1, SeqCst);
            }
        }
        if self.left.fetch_sub(1, SeqCst) != 1 {
            self.last.store(value, SeqCst);
        }
        true
    }

    fn reached_zero(&self, fence: Option<&impl Fence>, gate: &Gate) {
        let value = gate.swap(0, SeqCst);
        if value != 0
            && self.left.fetch_sub(1, SeqCst) == 1
            && let Some(fence) = fence
        {
            fence.signal(value);
        }
    }
}

fn index(side: &Side) -> usize {
    usize::from(std::ptr::eq(side, &HEAP))
}

fn fence(at: usize) -> Option<&'static ID3D12Fence> {
    FENCES[at]
        .get_or_init(|| {
            let host = crate::host::host()?;
            // SAFETY: plain creation on the live device.
            unsafe { host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.ok()
        })
        .as_ref()
}

/// A take of `side`'s uploads is made, its writers are in `counts`: whether
/// they are left to the card. If not, the caller waits for them.
pub(crate) fn leave<'a>(side: &'static Side, counts: impl Iterator<Item = (&'a AtomicUsize, &'a Gate)>) -> bool {
    if !crate::abtest::on(crate::abtest::Change::Card).unwrap_or_else(on) {
        return false;
    }
    let Some(fence) = fence(index(side)) else { return false };
    let before = side.last.load(SeqCst);
    let left = side.leave_to(fence, counts);
    if !left {
        COUNTS[2].fetch_add(1, SeqCst);
    } else if side.last.load(SeqCst) != before {
        COUNTS[0].fetch_add(1, SeqCst);
        watch();
    }
    left
}

/// The count beside `gate` has just reached zero.
#[inline]
pub(crate) fn reached_zero(side: &'static Side, gate: &Gate) {
    if gate.load(SeqCst) != 0 {
        side.reached_zero(fence(index(side)), gate);
    }
}

/// Lists are about to be sent to `queue`: it runs them behind the copies
/// left to the card.
pub(crate) fn before_lists(queue: &ID3D12CommandQueue) {
    for (at, side) in SIDES.iter().enumerate() {
        let last = side.last.load(SeqCst);
        if last == 0 {
            continue;
        }
        let Some(fence) = fence(at) else { continue };
        if fence.done() >= last {
            continue;
        }
        COUNTS[1].fetch_add(1, SeqCst);
        // SAFETY: live objects; the value is signalled by the last writer.
        if let Err(error) = unsafe { queue.Wait(fence, last) } {
            tracing::error!(%error, "late copies: a host queue could not wait, the title waits");
            let began = Instant::now();
            while fence.done() < last && began.elapsed() < MOST {
                std::thread::yield_now();
            }
        }
    }
}

/// Takes left to the card, waits of host queues and takes waited for on the
/// processor since the last call.
pub(crate) fn counts() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.swap(0, SeqCst))
}

/// A thread that lets the card go on should a copy never end: the title must
/// not hang for it.
fn watch() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let started = std::thread::Builder::new().name("larp-late-copies".into()).spawn(|| {
            let mut seen = [(0, Instant::now()); 2];
            loop {
                std::thread::sleep(Duration::from_millis(25));
                for (at, side) in SIDES.iter().enumerate() {
                    let last = side.last.load(SeqCst);
                    let Some(fence) = fence(at) else { continue };
                    if fence.done() >= last || seen[at].0 != last {
                        seen[at] = (last, Instant::now());
                    } else if seen[at].1.elapsed() >= MOST {
                        tracing::warn!(side = at, value = last, "late copies: a copy has not ended for 200 ms, the card goes on");
                        fence.signal(last);
                    }
                }
            }
        });
        if let Err(error) = started {
            tracing::warn!(%error, "late copies: no thread to watch them");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    struct Fake(AtomicU64);
    impl Fence for Fake {
        fn done(&self) -> u64 {
            self.0.load(SeqCst)
        }
        fn signal(&self, value: u64) {
            assert!(self.0.swap(value, SeqCst) < value, "values go up");
        }
    }

    #[test]
    fn nothing_is_left_when_every_copy_has_ended() {
        let (side, fence) = (Side::new(), Fake(AtomicU64::new(0)));
        let (count, gate) = (AtomicUsize::new(0), Gate::new(0));
        assert!(side.leave_to(&fence, [(&count, &gate)].into_iter()));
        assert_eq!((side.last.load(SeqCst), fence.done(), side.left.load(SeqCst)), (0, 0, 0));
    }

    #[test]
    fn the_last_of_the_copies_signals_and_the_next_take_must_wait_for_it() {
        let (side, fence) = (Side::new(), Fake(AtomicU64::new(0)));
        let counts = [AtomicUsize::new(1), AtomicUsize::new(0), AtomicUsize::new(1)];
        let gates = [const { Gate::new(0) }; 3];
        let all = || counts.iter().zip(&gates);
        assert!(side.leave_to(&fence, all()));
        assert_eq!(side.last.load(SeqCst), 1);
        side.reached_zero(Some(&fence), &gates[0]);
        assert_eq!(fence.done(), 0);
        assert!(!side.leave_to(&fence, all()), "one is still copying");
        side.reached_zero(Some(&fence), &gates[2]);
        assert_eq!(fence.done(), 1);
        assert!(side.leave_to(&fence, all()));
    }

    /// Writers of two counts by the parity of the generation, as the callers
    /// have them, against a take that never waits for its own: whenever the
    /// fence has reached a take's value, that take's bytes are all there.
    #[test]
    fn bytes_are_there_once_the_fence_is() {
        const WRITERS: usize = 4;
        const EACH: usize = 20_000;
        let (side, fence) = (Side::new(), Fake(AtomicU64::new(0)));
        let counts: [[AtomicUsize; 2]; WRITERS] = [const { [const { AtomicUsize::new(0) }; 2] }; WRITERS];
        let gates: [[Gate; 2]; WRITERS] = [const { [const { Gate::new(0) }; 2] }; WRITERS];
        // The generation, and the uploads queued in it.
        let queue = std::sync::Mutex::new((0usize, Vec::<usize>::new()));
        let bytes: Vec<AtomicBool> = (0..WRITERS * EACH).map(|_| AtomicBool::new(false)).collect();
        let writing = AtomicUsize::new(WRITERS);
        std::thread::scope(|s| {
            for w in 0..WRITERS {
                let (side, fence, counts, gates, queue, bytes, writing) = (&side, &fence, &counts, &gates, &queue, &bytes, &writing);
                s.spawn(move || {
                    for i in 0..EACH {
                        let at = w * EACH + i;
                        let parity = {
                            let mut q = queue.lock().unwrap();
                            let parity = q.0 & 1;
                            counts[w][parity].fetch_add(1, SeqCst);
                            q.1.push(at);
                            parity
                        };
                        if i % 64 == 0 {
                            std::thread::yield_now();
                        }
                        bytes[at].store(true, SeqCst);
                        if counts[w][parity].fetch_sub(1, SeqCst) == 1 {
                            side.reached_zero(Some(fence), &gates[w][parity]);
                        }
                    }
                    writing.fetch_sub(1, SeqCst);
                });
            }
            let (mut seen, mut left) = (0, 0);
            while seen < WRITERS * EACH {
                // What the take before left.
                let before = queue.lock().unwrap().0.wrapping_sub(1) & 1;
                while counts.iter().any(|c| c[before].load(SeqCst) != 0) {
                    std::thread::yield_now();
                }
                let (taken, parity) = {
                    let mut q = queue.lock().unwrap();
                    let parity = q.0 & 1;
                    q.0 += 1;
                    (std::mem::take(&mut q.1), parity)
                };
                let was = side.last.load(SeqCst);
                if side.leave_to(&fence, counts.iter().zip(&gates).map(|(c, g)| (&c[parity], &g[parity]))) {
                    let last = side.last.load(SeqCst);
                    left += usize::from(last != was);
                    while fence.done() < last {
                        std::hint::spin_loop();
                    }
                } else {
                    while counts.iter().any(|c| c[parity].load(SeqCst) != 0) {
                        std::thread::yield_now();
                    }
                }
                assert!(taken.iter().all(|&at| bytes[at].load(SeqCst)), "bytes read before they were written");
                seen += taken.len();
            }
            assert!(left > 0, "no copy was ever left to the fence");
        });
    }
}
