//! Even frames: a finished frame that is early is held a moment, so frames
//! are shown an even time apart. Our own change, for a PC where the
//! processor decides the frame rate and list helpers finish frames a little
//! early or late in turn.
//!
//! The learned pace is a running average of what is really shown. A frame is
//! shown no sooner than just under that average after the last one, so a hold
//! costs no frame rate by itself. If every recent frame had to be held, the
//! game can go faster than the pace and the pace drops to follow it. A late
//! frame is shown at once. This takes the place of Vodka's own pacer
//! (`framepace`), which stops at 50 ms.
//!
//! The hold comes first in the title's present call, before any lock, and the
//! pace is taken where the picture is really handed to Windows. The usual
//! time between the two is learned and counted in.
//!
//! A hold is a picture shown later, so this is off unless asked for.
//! `LARP_EVEN_FRAMES`: unset or `0` off; `1` follows "Smooth frame pacing";
//! `always` stays on when that setting is off (the benchmark turns it off).

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Held to this share of the pace, so holds drain when nothing is late.
const UNDER: f64 = 0.98;
/// How quickly the pace follows what is shown.
const FOLLOW: f64 = 0.1;
/// The longest hold.
const MOST_MS: f64 = 25.0;
/// Frames looked back at for spare time, and how much of it is given back.
const LOOK: usize = 14;
const GIVE_BACK: f64 = 0.8;
const SPARE_MS: f64 = 1.0;
/// A longer gap is a loading pause or a menu: start afresh.
const PAUSE_MS: f64 = 250.0;
/// Quicker than this the title's own cap does the pacing.
const LEAST_MS: f64 = 18.0;
/// How quickly the usual time from the hold to the real present is learned.
const WORK_FOLLOW: f64 = 0.2;

#[derive(Default)]
pub(super) struct Even {
    /// The last real present.
    last: Option<Instant>,
    /// When the frame now on its way was let go, and the usual time from there.
    let_go: Option<Instant>,
    work_ms: f64,
    pace_ms: f64,
    holds: [f64; LOOK],
    seen: usize,
}

impl Even {
    /// How long the frame that is ready at `now` is held.
    pub(super) fn hold(&mut self, now: Instant) -> Duration {
        let Some(last) = self.last else { return Duration::ZERO };
        let gap = ms(now.saturating_duration_since(last)) + self.work_ms;
        if gap > PAUSE_MS {
            *self = Self::default();
            return Duration::ZERO;
        }
        if self.pace_ms == 0.0 {
            self.pace_ms = gap;
        }
        let hold = if self.pace_ms < LEAST_MS { 0.0 } else { (self.pace_ms * UNDER - gap).clamp(0.0, MOST_MS) };
        self.holds[self.seen % LOOK] = hold;
        self.seen += 1;
        Duration::from_secs_f64(hold / 1e3)
    }

    pub(super) fn let_go(&mut self, now: Instant) {
        self.let_go = Some(now);
    }

    /// The frame is handed to Windows at `now`.
    pub(super) fn shown(&mut self, now: Instant) {
        if let Some(let_go) = self.let_go.take() {
            let work = ms(now.saturating_duration_since(let_go)).min(PAUSE_MS);
            self.work_ms += (work - self.work_ms) * WORK_FOLLOW;
        }
        let Some(last) = self.last.replace(now) else { return };
        if self.pace_ms == 0.0 {
            return;
        }
        // One long frame moves the pace no more than one and a half would.
        let gap = ms(now.saturating_duration_since(last)).min(self.pace_ms * 1.5);
        self.pace_ms += (gap - self.pace_ms) * FOLLOW;
        if self.seen >= LOOK {
            let spare = self.holds.iter().copied().fold(f64::MAX, f64::min);
            if spare > SPARE_MS {
                self.pace_ms -= spare * GIVE_BACK;
                self.seen = 0;
            }
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Off,
    Setting,
    Always,
}

fn parse(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some(v) if v.eq_ignore_ascii_case("always") => Mode::Always,
        Some(v) if ["1", "on", "true", "yes"].iter().any(|s| v.eq_ignore_ascii_case(s)) => Mode::Setting,
        _ => Mode::Off,
    }
}

pub(super) fn on() -> bool {
    // The unit tests check Vodka's own clock.
    if cfg!(test) {
        return false;
    }
    static MODE: OnceLock<Mode> = OnceLock::new();
    let mode = *MODE.get_or_init(|| {
        let mode = parse(std::env::var("LARP_EVEN_FRAMES").ok().as_deref());
        tracing::info!(?mode, "even frames: early frames are held to an even pace (LARP_EVEN_FRAMES)");
        mode
    });
    match mode {
        Mode::Off => false,
        Mode::Setting => super::framepace::enabled(),
        Mode::Always => true,
    }
}

#[derive(Default)]
struct Shared {
    even: Even,
    logged: Option<Instant>,
    frames: u32,
    held: u32,
    held_ms: f64,
    longest_ms: f64,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn shared<T>(with: impl FnOnce(&mut Shared) -> T) -> T {
    with(SHARED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default))
}

fn active() -> bool {
    on() && !crate::dlssfg::OBSERVED.generating()
}

/// First in the title's present call, before it takes any lock.
pub(crate) fn before_present() {
    if !active() {
        return;
    }
    let now = Instant::now();
    let hold = shared(|s| {
        let hold = s.even.hold(now);
        if !hold.is_zero() {
            s.held += 1;
            s.held_ms += ms(hold);
            s.longest_ms = s.longest_ms.max(ms(hold));
        }
        hold
    });
    if !hold.is_zero() {
        let (waited, _) = super::wait_for_deadline(now + hold);
        crate::host::note_hitch_us(crate::host::HITCH_ADAPTIVE_WAIT, waited.as_micros() as u64);
    }
    shared(|s| s.even.let_go(Instant::now()));
}

/// Right before the picture is handed to Windows.
pub(crate) fn presenting() {
    if !active() {
        return;
    }
    let now = Instant::now();
    shared(|s| {
        s.even.shown(now);
        s.frames += 1;
        if now.saturating_duration_since(*s.logged.get_or_insert(now)) >= Duration::from_secs(5) {
            tracing::info!(
                frames = s.frames, held = s.held,
                average_ms = format_args!("{:.1}", s.held_ms / f64::from(s.frames)),
                longest_ms = format_args!("{:.1}", s.longest_ms),
                pace_ms = format_args!("{:.1}", s.even.pace_ms),
                after_ms = format_args!("{:.1}", s.even.work_ms),
                "even frames: held before they were shown"
            );
            (s.logged, s.frames, s.held, s.held_ms, s.longest_ms) = (Some(now), 0, 0, 0.0, 0.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows frames that would be ready `gaps` ms apart; the game may be one
    /// frame ahead. Returns the gaps between the frames shown.
    fn run(even: &mut Even, clock: &mut Instant, gaps: impl IntoIterator<Item = f64>) -> Vec<f64> {
        let at = |t: Instant, by: f64| t + Duration::from_secs_f64(by / 1e3);
        let (mut ready, mut shown) = (*clock, *clock);
        let mut out = vec![];
        for gap in gaps {
            ready = at(ready, gap).max(at(shown, gap * 0.35));
            let release = ready + even.hold(ready);
            even.shown(release);
            out.push(ms(release - shown));
            shown = release;
        }
        *clock = shown;
        out
    }

    fn jump(gaps: &[f64]) -> f64 {
        gaps.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (gaps.len() - 1) as f64
    }

    fn mean(gaps: &[f64]) -> f64 {
        gaps.iter().sum::<f64>() / gaps.len() as f64
    }

    #[test]
    fn long_and_short_frames_are_evened_out_at_the_same_rate() {
        let (mut even, mut clock) = (Even::default(), Instant::now());
        let shown = run(&mut even, &mut clock, (0..400).map(|i| if i % 2 == 0 { 45.0 } else { 65.0 }));
        let late = &shown[100..];
        assert!(jump(late) < 5.0, "{}", jump(late));
        assert!((mean(late) - 55.0).abs() < 0.6, "{}", mean(late));
    }

    #[test]
    fn a_faster_scene_is_followed_within_two_seconds() {
        let (mut even, mut clock) = (Even::default(), Instant::now());
        run(&mut even, &mut clock, [60.0; 100]);
        let shown = run(&mut even, &mut clock, [34.0; 200]);
        let settled = shown.iter().position(|&g| g < 36.0).unwrap();
        assert!(shown[..settled].iter().sum::<f64>() < 2_000.0, "{settled}");
        assert!(mean(&shown[100..]) < 34.4, "{}", mean(&shown[100..]));
    }

    #[test]
    fn the_work_after_a_hold_is_learned() {
        let (mut even, mut now) = (Even::default(), Instant::now());
        let at = |t: Instant, by: f64| t + Duration::from_secs_f64(by / 1e3);
        even.shown(now);
        let mut gaps = vec![];
        for i in 0..300 {
            // Ready 40 or 48 ms after the last present, then 6 ms of work.
            let ready = at(now, if i % 2 == 0 { 40.0 } else { 48.0 });
            let let_go = ready + even.hold(ready);
            even.let_go(let_go);
            let shown = at(let_go, 6.0);
            even.shown(shown);
            gaps.push(ms(shown - now));
            now = shown;
        }
        assert!((even.work_ms - 6.0).abs() < 0.01);
        assert!(jump(&gaps[100..]) < 3.0, "{}", jump(&gaps[100..]));
    }

    #[test]
    fn late_frames_pauses_and_quick_frames_are_never_held() {
        let (mut even, mut clock) = (Even::default(), Instant::now());
        run(&mut even, &mut clock, [50.0; 60]);
        let at = |by| clock + Duration::from_millis(by);
        assert_eq!(even.hold(at(90)), Duration::ZERO);
        assert_eq!(even.hold(at(400)), Duration::ZERO);
        assert!(even.last.is_none() && even.pace_ms == 0.0);
        let (mut even, mut clock) = (Even::default(), Instant::now());
        assert!(run(&mut even, &mut clock, [10.0; 100]).iter().all(|&g| (g - 10.0).abs() < 0.01));
    }

    #[test]
    fn a_hold_is_never_longer_than_its_limit() {
        let (mut even, mut clock) = (Even::default(), Instant::now());
        run(&mut even, &mut clock, [200.0; 60]);
        assert!(even.hold(clock + Duration::from_millis(5)) <= Duration::from_secs_f64(MOST_MS / 1e3));
    }

    #[test]
    fn the_switch_follows_the_setting_unless_told_otherwise() {
        assert_eq!(parse(None), Mode::Off);
        assert_eq!(parse(Some("1")), Mode::Setting);
        assert_eq!(parse(Some(" off ")), Mode::Off);
        assert_eq!(parse(Some("0")), Mode::Off);
        assert_eq!(parse(Some("Always")), Mode::Always);
    }
}
