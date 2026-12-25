//! Ours, for tests: `LARP_AB=record,loaders,card,load` turns the named
//! changes on and off within one run, so both ways are measured in the same
//! places with the same other programs open. The first name changes every
//! step, the second every two, the third every four and so on: every
//! combination comes round equally often, and one run measures all of them.
//! The way is chosen as the title presents, from the processor's clock, and
//! stays for whole frames; the scoring reads the same clock from the
//! benchmark's frame list. Without the variable nothing changes.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// One step, in tenths of a second.
const STEP: u64 = 25;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    /// The recording threads' priority (`LARP_RECORD_PRIORITY`).
    Record,
    /// At most three loading threads take reads.
    Loaders,
    /// The card waits for late copies (`LARP_LATE_COPIES`).
    Card,
    /// Loading gives way to the frame (`LARP_LOAD_FRAME_FIRST`).
    Load,
    /// The game comes before other programs (`LARP_GAME_FIRST`).
    First,
}

const NAMES: [(&str, Change); 5] = [
    ("record", Change::Record),
    ("loaders", Change::Loaders),
    ("card", Change::Card),
    ("load", Change::Load),
    ("first", Change::First),
];

/// The bit of each change, or 32 for one that is not tested.
type Bits = [u32; NAMES.len()];

static NOW: AtomicU32 = AtomicU32::new(0);

fn parse(value: Option<&str>) -> Option<Bits> {
    let mut bits = [32; NAMES.len()];
    let mut next = 0;
    for name in value?.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if let Some((_, change)) = NAMES.iter().find(|n| n.0.eq_ignore_ascii_case(name)) {
            if bits[*change as usize] == 32 {
                bits[*change as usize] = next;
                next += 1;
            }
        } else {
            tracing::warn!("LARP_AB: no change is called {name}");
        }
    }
    (next > 0).then_some(bits)
}

fn bits() -> Option<&'static Bits> {
    static BITS: OnceLock<Option<Bits>> = OnceLock::new();
    BITS.get_or_init(|| {
        let value = std::env::var("LARP_AB").ok();
        let bits = parse(value.as_deref());
        if bits.is_some() {
            tracing::info!(step_ms = STEP * 100, order = value, "changes are turned on and off within this run (LARP_AB)");
        }
        bits
    })
    .as_ref()
}

/// Whether `change` is on now, or `None` if it is not tested this way.
pub fn on(change: Change) -> Option<bool> {
    let bit = bits()?[change as usize];
    (bit < 32).then(|| NOW.load(Relaxed) >> bit & 1 == 1)
}

fn step(ticks: u64, hz: u64) -> u32 {
    (ticks / (hz * STEP / 10).max(1)) as u32
}

/// The title presents: from here on the next frame.
pub(crate) fn presents() {
    if bits().is_none() {
        return;
    }
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut ticks, mut hz) = (0i64, 0i64);
    // SAFETY: a place for one number each.
    unsafe {
        QueryPerformanceCounter(&mut ticks);
        QueryPerformanceFrequency(&mut hz);
    }
    NOW.store(step(ticks as u64, hz as u64), Relaxed);
    if let Some(first) = on(Change::First) {
        crate::gamefirst::set(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_get_their_bits_in_order() {
        assert_eq!(parse(None), None);
        assert_eq!(parse(Some(" , ")), None);
        let bits = parse(Some("loaders, card,record,card")).unwrap();
        assert_eq!(bits[Change::Loaders as usize], 0);
        assert_eq!(bits[Change::Card as usize], 1);
        assert_eq!(bits[Change::Record as usize], 2);
        assert_eq!(bits[Change::Load as usize], 32);
    }

    #[test]
    fn every_combination_comes_round_equally_often() {
        let hz = 10_000_000;
        let mut seen = [0; 8];
        for tenth in 0..8 * 25 * 6 {
            seen[(step(tenth * hz / 10, hz) & 7) as usize] += 1;
        }
        assert_eq!(seen, [150; 8]);
        assert_eq!(step(25_000_000 - 1, hz), 0);
        assert_eq!(step(25_000_000, hz), 1);
    }
}
