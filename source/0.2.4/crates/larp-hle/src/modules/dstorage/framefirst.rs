//! Loading gives way to the frame. Our own change, for a processor of 12
//! threads or fewer that the game keeps full.
//!
//! Loading threads unpack at the frame threads' priority. In a burst they
//! took more than a whole processor thread from the frame, and one frame in
//! four was then a long one (one in seventy otherwise). Now a loading thread
//! unpacks a read below normal priority and is back at normal before it
//! takes a lock or hands the data over. Three things keep reads moving, as
//! the game's world can stand still until they are there: the first loading
//! thread always stays at normal, a read that waited too long is unpacked at
//! normal, by more threads the longer it waited (all of them in the end),
//! and the first thread lifts a read that has been unpacking for too long.
//! (The queue's class says nothing here: the title marks every read
//! realtime.)
//!
//! `LARP_LOAD_FRAME_FIRST`: how many threads may be lifted for reads that
//! waited too long (default 1); `0` is Vodka's way. A `LARP_DSTORAGE_PRIORITY`
//! of the user's own, efficiency cores or more threads leave it off.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A read this old is late, or this old for a high or realtime queue.
const LATE: Duration = Duration::from_millis(25);
const LATE_HIGH: Duration = Duration::from_millis(8);
/// A read unpacking below normal for this long is lifted.
const STUCK: Duration = Duration::from_millis(20);
/// How often the first thread looks for one while it has nothing to do.
pub(super) const LOOK: Duration = Duration::from_millis(8);
const SLOTS: usize = 64;
/// Reads this old may take two threads more, and this old any thread: a
/// backlog, not a burst.
const LONG: Duration = Duration::from_millis(50);
const BACKLOG: Duration = Duration::from_millis(120);
/// The game's queues are low, normal, high and realtime (0 to 3).
const HIGH: usize = 2;
const CLASSES: usize = 4;

pub(super) fn parse(value: Option<&str>) -> Option<usize> {
    match value.map(str::trim) {
        None | Some("") => Some(1),
        Some(v) if ["off", "false", "no"].iter().any(|s| v.eq_ignore_ascii_case(s)) => None,
        Some(v) => v.parse().map_or(Some(1), |n: usize| (n != 0).then_some(n.min(SLOTS))),
    }
}

/// How many threads may be lifted, or `None` for Vodka's way.
pub(super) fn chosen(value: Option<&str>, threads: usize, ecores: usize, own_priority: bool) -> Option<usize> {
    if own_priority || threads > 12 || ecores != 0 { None } else { parse(value) }
}

pub(super) fn late(class: usize, waited: Duration) -> bool {
    waited >= LATE || class >= HIGH && waited >= LATE_HIGH
}

/// How one read is unpacked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Way {
    Normal,
    Lifted,
    Below,
}

/// Counts the threads lifted for late reads.
pub(super) struct Lifts(AtomicUsize);

pub(super) static LIFTS: Lifts = Lifts(AtomicUsize::new(0));

impl Lifts {
    pub(super) fn way(&self, reader: usize, class: usize, waited: Duration, most: usize) -> Way {
        if reader == 0 || waited >= BACKLOG {
            return Way::Normal;
        }
        let late = late(class, waited);
        let most = if waited >= LONG { most + 2 } else { most };
        let lift = late
            && self.0.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < most).then_some(n + 1)).is_ok();
        if lift { Way::Lifted } else { Way::Below }
    }

    pub(super) fn done(&self, way: Way) {
        if way == Way::Lifted {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Reads now unpacking below normal: since when, and on which thread.
pub(super) struct Below(Mutex<[Option<(Instant, usize)>; SLOTS]>);

pub(super) static BELOW: Below = Below(Mutex::new([None; SLOTS]));

impl Below {
    fn slots(&self) -> std::sync::MutexGuard<'_, [Option<(Instant, usize)>; SLOTS]> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn enter(&self, reader: usize, thread: usize, now: Instant) {
        if let Some(slot) = self.slots().get_mut(reader) {
            *slot = Some((now, thread));
        }
    }

    pub(super) fn leave(&self, reader: usize) {
        if let Some(slot) = self.slots().get_mut(reader) {
            *slot = None;
        }
    }

    /// Lifts each read that has been at it too long, once. A thread leaves
    /// its slot under this lock before it sets its own priority, so a lift
    /// can't reach it later than that.
    pub(super) fn lift_stuck(&self, now: Instant, mut lift: impl FnMut(usize)) {
        for slot in self.slots().iter_mut() {
            let Some((since, thread)) = *slot else { continue };
            if now.saturating_duration_since(since) >= STUCK {
                lift(thread);
                STUCKS.fetch_add(1, Ordering::Relaxed);
                *slot = None;
            }
        }
    }
}

static STUCKS: AtomicU32 = AtomicU32::new(0);
static READS: AtomicU32 = AtomicU32::new(0);
static LOW: AtomicU32 = AtomicU32::new(0);
static LIFTED: AtomicU32 = AtomicU32::new(0);
static LATES: AtomicU32 = AtomicU32::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);
static RAN_US: AtomicU64 = AtomicU64::new(0);
static LONGEST_US: AtomicU64 = AtomicU64::new(0);
/// Reads of each class, and how long they waited and ran in microseconds.
static BY_CLASS: [[AtomicU64; 2]; CLASSES] = [const { [const { AtomicU64::new(0) }; 2] }; CLASSES];
static LOGGED: Mutex<Option<Instant>> = Mutex::new(None);

/// Counts one finished read, in Vodka's way too, and logs every five seconds
/// how long reads took: this shows whether graphics load in later.
pub(super) fn count(way: Option<Way>, class: usize, late: bool, waited: Duration, ran: Duration) {
    let us = |d: Duration| d.as_micros() as u64;
    READS.fetch_add(1, Ordering::Relaxed);
    LATES.fetch_add(u32::from(late), Ordering::Relaxed);
    LOW.fetch_add(u32::from(way == Some(Way::Below)), Ordering::Relaxed);
    LIFTED.fetch_add(u32::from(way == Some(Way::Lifted)), Ordering::Relaxed);
    WAITED_US.fetch_add(us(waited), Ordering::Relaxed);
    RAN_US.fetch_add(us(ran), Ordering::Relaxed);
    LONGEST_US.fetch_max(us(waited + ran), Ordering::Relaxed);
    let of = &BY_CLASS[class.min(CLASSES - 1)];
    of[0].fetch_add(1, Ordering::Relaxed);
    of[1].fetch_add(us(waited + ran), Ordering::Relaxed);
    let Ok(mut logged) = LOGGED.try_lock() else { return };
    let now = Instant::now();
    if now.saturating_duration_since(*logged.get_or_insert(now)) < Duration::from_secs(5) {
        return;
    }
    *logged = Some(now);
    let reads = READS.swap(0, Ordering::Relaxed).max(1);
    let each = |sum: &AtomicU64| sum.swap(0, Ordering::Relaxed) as f64 / 1e3 / f64::from(reads);
    tracing::info!(
        reads,
        late = LATES.swap(0, Ordering::Relaxed),
        below = LOW.swap(0, Ordering::Relaxed),
        lifted = LIFTED.swap(0, Ordering::Relaxed),
        stuck = STUCKS.swap(0, Ordering::Relaxed),
        waited_ms = format_args!("{:.2}", each(&WAITED_US)),
        ran_ms = format_args!("{:.2}", each(&RAN_US)),
        longest_ms = format_args!("{:.1}", LONGEST_US.swap(0, Ordering::Relaxed) as f64 / 1e3),
        frame_first = way.is_some(),
        classes = format_args!("{}", classes()),
        "loading: reads and how long they took"
    );
}

/// "low 12x3.4ms ...": the reads of each class and how long one took.
fn classes() -> String {
    let names = ["low", "normal", "high", "realtime"];
    let mut out = String::new();
    for (name, of) in names.iter().zip(&BY_CLASS) {
        let (n, us) = (of[0].swap(0, Ordering::Relaxed), of[1].swap(0, Ordering::Relaxed));
        if n != 0 {
            out += &format!("{name} {n}x{:.1}ms ", us as f64 / 1e3 / n as f64);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_shared_twelve_thread_processor_is_changed() {
        assert_eq!(chosen(None, 12, 0, false), Some(1));
        assert_eq!(chosen(Some("2"), 12, 0, false), Some(2));
        assert_eq!(chosen(Some("0"), 12, 0, false), None);
        assert_eq!(chosen(Some(" OFF "), 12, 0, false), None);
        assert_eq!(chosen(Some("what"), 12, 0, false), Some(1));
        assert_eq!(chosen(None, 16, 0, false), None);
        assert_eq!(chosen(None, 12, 4, false), None);
        assert_eq!(chosen(None, 12, 0, true), None);
    }

    #[test]
    fn more_threads_are_lifted_the_longer_a_read_waited() {
        let ms = Duration::from_millis;
        let lifts = Lifts(AtomicUsize::new(0));
        assert_eq!(lifts.way(0, 0, ms(0), 1), Way::Normal, "the first thread");
        assert_eq!(lifts.way(1, 0, ms(1), 1), Way::Below);
        let first = lifts.way(2, 0, ms(30), 1);
        assert_eq!(first, Way::Lifted);
        assert_eq!(lifts.way(3, 0, ms(30), 1), Way::Below, "one at a time");
        let more = [lifts.way(3, 0, ms(60), 1), lifts.way(4, 0, ms(60), 1)];
        assert_eq!(more, [Way::Lifted; 2]);
        assert_eq!(lifts.way(5, 0, ms(60), 1), Way::Below);
        assert_eq!(lifts.way(5, 0, ms(120), 1), Way::Normal, "a backlog takes every thread");
        lifts.done(Way::Below);
        lifts.done(Way::Normal);
        assert_eq!(lifts.way(5, 0, ms(60), 1), Way::Below);
        for way in [first, more[0], more[1]] {
            lifts.done(way);
        }
        assert_eq!(lifts.way(3, 0, ms(30), 1), Way::Lifted);
    }

    #[test]
    fn a_stuck_read_is_lifted_once() {
        let below = Below(Mutex::new([None; SLOTS]));
        let now = Instant::now();
        below.enter(1, 11, now);
        below.enter(2, 22, now + Duration::from_millis(15));
        let mut lifted = vec![];
        below.lift_stuck(now + Duration::from_millis(10), |t| lifted.push(t));
        assert!(lifted.is_empty());
        below.lift_stuck(now + Duration::from_millis(21), |t| lifted.push(t));
        assert_eq!(lifted, [11]);
        below.leave(1);
        below.leave(2);
        below.lift_stuck(now + Duration::from_secs(1), |t| lifted.push(t));
        assert_eq!(lifted, [11]);
    }

    #[test]
    fn late_is_sooner_for_a_high_queue() {
        let ms = Duration::from_millis;
        assert!(!late(0, ms(24)) && late(0, ms(25)));
        assert!(!late(2, ms(7)) && late(2, ms(8)) && !late(1, ms(8)));
    }
}
