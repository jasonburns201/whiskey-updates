//! Balanced hand-over (`LARP_THIN_BALANCE`, on unless `0`): a piece of a
//! list goes to a thread of ours only when one can begin it now. Else the
//! title's thread that recorded it translates it at once, as without the
//! deferral. So no queue forms, and little is left when the list is
//! submitted.
//!
//! Why: on a 6-core Zen 2 the deferral alone made frames 5-12% shorter, but
//! uneven. In 90% of the long frames the submission waited more than 10 ms
//! for lists our threads had not come to: six recording threads and six of
//! ours do not fit twelve processors the title already keeps busy, and every
//! list queued behind them was waited for in one go. Without the deferral
//! that wait is nothing.
//!
//! The rule, at each piece handed over ([`Balance::helper`]):
//! - the title's threads that record now and ours at work stay within
//!   [`Balance::threads`]. While fewer record, more of ours may work;
//! - one of ours has to be asleep with nothing queued before it.
//!
//! A list that one of ours is at stays with it, in order. Its recorder may
//! run ahead by [`Balance::lag`] pieces and then waits for it to come close
//! again; when the title closes the list, by [`Balance::close_lag`].
//!
//! By Jason and Claude, on VODKA by SKUZA and contributors (GPL-3.0-or-later).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// What is allowed, from the environment ([`Balance::from`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Balance {
    pub(super) on: bool,
    /// `LARP_THIN_BALANCE_THREADS`: the title's recording threads and ours at
    /// work together.
    pub(super) threads: usize,
    /// `LARP_THIN_BALANCE_LAG`: the pieces a recorder may be ahead of the
    /// thread of ours at its list.
    pub(super) lag: u64,
    /// `LARP_THIN_BALANCE_CLOSE_LAG`: the same once the list is closed.
    pub(super) close_lag: u64,
    /// `LARP_THIN_BALANCE_JOIN=1`: small lists are still kept for their
    /// submission and joined there (fewer host lists, but work and a wait at
    /// the submission).
    pub(super) join: bool,
}

/// Said at most, so that a typing error does not make a queue again.
const THREADS_MOST: usize = 64;

impl Balance {
    /// `cores`: the processor cores of the title's pool; `logical`: its
    /// processors (used where the cores are not known).
    pub(super) fn from(cores: usize, logical: usize, asked: impl Fn(&str) -> Option<String>) -> Self {
        let text = |name: &str| asked(name).map(|v| v.trim().to_ascii_lowercase());
        let number = |name: &str| text(name).and_then(|v| v.parse::<usize>().ok());
        let is_off = |name: &str| text(name).is_some_and(|v| matches!(v.as_str(), "0" | "off" | "false" | "no"));
        let is_on = |name: &str| text(name).is_some_and(|v| matches!(v.as_str(), "1" | "on" | "true" | "yes"));
        let cores = if cores == 0 { logical.div_ceil(2) } else { cores }.max(1);
        Balance {
            on: !is_off("LARP_THIN_BALANCE"),
            // A third over the cores: 8 on six, where six record.
            threads: number("LARP_THIN_BALANCE_THREADS").filter(|&n| n != 0).unwrap_or(cores + cores.div_ceil(3)).min(THREADS_MOST),
            lag: number("LARP_THIN_BALANCE_LAG").filter(|&n| n != 0).unwrap_or(4) as u64,
            close_lag: number("LARP_THIN_BALANCE_CLOSE_LAG").unwrap_or(1) as u64,
            join: is_on("LARP_THIN_BALANCE_JOIN"),
        }
    }

    /// Whether one of our threads can begin a piece now. `idle`: ours asleep;
    /// `queued`: entries they have been given and not taken; `working`: ours
    /// at work; `recording`: the title's threads that record.
    pub(super) fn helper(&self, idle: usize, queued: usize, working: usize, recording: usize) -> bool {
        idle > queued && working + queued < self.threads.saturating_sub(recording).max(1)
    }

    /// Whether a recorder has to wait for the thread of ours at its list.
    pub(super) fn too_far(&self, handed: u64, translated: u64, closed: bool) -> bool {
        handed.saturating_sub(translated) > if closed { self.close_lag } else { self.lag }
    }
}

/// Since the last line: pieces given to threads of ours, translated by the
/// title's thread for want of one, lists' ends it translated, waits of a
/// recorder that was too far ahead and their microseconds, submissions, their
/// microseconds waiting for lists, and the longest of them.
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
pub(super) const GIVEN: usize = 0;
pub(super) const OWN: usize = 1;
pub(super) const ENDS: usize = 2;
pub(super) const CAUGHT_UP: usize = 3;
pub(super) const CAUGHT_UP_US: usize = 4;
const SENT: usize = 5;
const WAITED_US: usize = 6;
const LONGEST_US: usize = 7;

pub(super) fn count(at: usize, n: u64) {
    COUNTS[at].fetch_add(n, Relaxed);
}

/// A submission waited `us` for its lists.
pub(super) fn submitted(us: u64) {
    count(SENT, 1);
    count(WAITED_US, us);
    COUNTS[LONGEST_US].fetch_max(us, Relaxed);
}

/// The counts since the last line, for `frames` frames.
pub(super) fn line(frames: f64) -> String {
    let c = COUNTS.each_ref().map(|c| c.swap(0, Relaxed) as f64);
    let per = |at: usize| c[at] / frames.max(1.0);
    format!(
        "balanced helpers, a frame: {:.0} pieces to helpers, {:.0} by the game's threads ({:.0} of them ends of lists); \
         {:.1} waits to let a helper catch up ({:.2} ms); {:.1} submissions waited {:.2} ms for lists (longest one {:.1} ms)",
        per(GIVEN),
        per(OWN) + per(ENDS),
        per(ENDS),
        per(CAUGHT_UP),
        per(CAUGHT_UP_US) / 1000.0,
        per(SENT),
        per(WAITED_US) / 1000.0,
        c[LONGEST_US] / 1000.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(cores: usize, logical: usize, set: &[(&str, &str)]) -> Balance {
        Balance::from(cores, logical, |name| set.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn six_cores_allow_two_helpers_beside_six_recorders() {
        let b = with(6, 12, &[]);
        assert_eq!(b, Balance { on: true, threads: 8, lag: 4, close_lag: 1, join: false });
        assert_eq!(with(0, 12, &[]), b, "the cores are not known");
        // Two may work while all six record, and no third.
        assert!(b.helper(6, 0, 0, 6) && b.helper(5, 0, 1, 6) && !b.helper(4, 0, 2, 6));
        // More as recorders end.
        assert!(b.helper(4, 0, 2, 5) && b.helper(1, 0, 5, 1));
    }

    #[test]
    fn a_queue_never_forms() {
        let b = with(6, 12, &[]);
        assert!(!b.helper(0, 0, 0, 0), "none asleep");
        assert!(!b.helper(1, 1, 0, 0), "the one asleep has an entry coming");
        assert!(!b.helper(6, 2, 0, 6), "entries on their way count as work");
        // Even with every place taken by recorders one helper may work.
        assert!(b.helper(6, 0, 0, 14) && !b.helper(5, 0, 1, 14));
    }

    #[test]
    fn a_recorder_waits_only_when_it_is_too_far_ahead() {
        let b = with(6, 12, &[]);
        assert!(!b.too_far(4, 0, false) && b.too_far(5, 0, false));
        assert!(!b.too_far(5, 4, true) && b.too_far(6, 4, true));
        assert!(!b.too_far(3, 4, true), "counts read apart");
        assert!(with(6, 12, &[("LARP_THIN_BALANCE_CLOSE_LAG", "0")]).too_far(5, 4, true));
    }

    #[test]
    fn switches_are_read_and_bad_values_ignored() {
        for v in ["0", " off ", "FALSE", "no"] {
            assert!(!with(6, 12, &[("LARP_THIN_BALANCE", v)]).on, "{v}");
        }
        assert!(with(6, 12, &[("LARP_THIN_BALANCE", "yes please")]).on);
        let b = with(6, 12, &[("LARP_THIN_BALANCE_THREADS", "10"), ("LARP_THIN_BALANCE_LAG", "2"), ("LARP_THIN_BALANCE_JOIN", "1")]);
        assert_eq!((b.threads, b.lag, b.join), (10, 2, true));
        let b = with(8, 16, &[("LARP_THIN_BALANCE_THREADS", "0"), ("LARP_THIN_BALANCE_LAG", "x")]);
        assert_eq!((b.threads, b.lag), (11, 4));
        assert_eq!(with(6, 12, &[("LARP_THIN_BALANCE_THREADS", "100000")]).threads, THREADS_MOST);
    }

    #[test]
    fn the_line_is_a_frames_share_and_starts_anew() {
        count(GIVEN, 20);
        count(OWN, 6);
        count(ENDS, 4);
        submitted(1500);
        submitted(500);
        let text = line(2.0);
        assert!(text.contains("10 pieces to helpers, 5 by the game's threads (2 of them"), "{text}");
        assert!(text.contains("1.0 submissions waited 1.00 ms for lists (longest one 1.5 ms)"), "{text}");
        assert!(line(1.0).contains("0 pieces to helpers"));
    }
}
