//! Ours (`LARP_STAGE_TIMES=1`, for tests): how long the submitting thread is
//! in each place of [`super::Place`], in any build. Every five seconds: each
//! place's milliseconds a frame, how much that changes from one frame to the
//! next, and how closely the change goes with the frame's own.

use std::cell::RefCell;
use std::time::Instant;

pub(super) const PLACES: usize = 26 + super::PARTS;
const NAMES: [&str; PLACES] = [
    "lock", "plan", "blocked", "sweep", "begin", "ask", "steps", "preludes", "flush", "snapshots", "pieces_send",
    "texture_send", "small_send", "card_before", "execute", "after", "sync", "queue", "join", "most", "land", "release",
    "present", "signal", "wait", "frame_wait",
    // Parts of the above ([`super::Part`]).
    "small:take", "small:WAIT", "heap:take", "heap:build", "heap:WAIT", "heap:record", "small:flush", "small:signal",
    "tiles", "tex:mips", "tex:flips",
];

pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_STAGE_TIMES").is_ok_and(|v| v.trim() == "1"))
}

struct Times {
    /// The place this thread is in, and since when.
    now: Option<(usize, Instant)>,
    /// This frame's microseconds in each place.
    frame: [f64; PLACES],
    shown: Option<Instant>,
    logged: Option<Instant>,
    /// Frames since the last line: the interval and each place, in ms.
    frames: Vec<(f64, [f64; PLACES])>,
}

thread_local!(static TIMES: RefCell<Times> =
    const { RefCell::new(Times { now: None, frame: [0.0; PLACES], shown: None, logged: None, frames: Vec::new() }) });

/// Goes on in `place`; returns the place that was left.
pub(super) fn go(place: Option<usize>) -> Option<usize> {
    TIMES.with(|t| {
        let mut t = t.borrow_mut();
        let now = Instant::now();
        let left = t.now.take();
        if let Some((at, since)) = left {
            t.frame[at.min(PLACES - 1)] += now.duration_since(since).as_secs_f64() * 1e6;
        }
        t.now = place.map(|p| (p, now));
        left.map(|l| l.0)
    })
}

/// The title presents: the frame's times end here.
pub(super) fn presented() {
    crate::cpusample::start();
    let line = TIMES.with(|t| {
        let mut t = t.borrow_mut();
        let now = Instant::now();
        let frame = std::mem::replace(&mut t.frame, [0.0; PLACES]).map(|us| us / 1e3);
        if let Some(before) = t.shown.replace(now) {
            let ms = now.duration_since(before).as_secs_f64() * 1e3;
            if ms < 250.0 {
                t.frames.push((ms, frame));
            }
        }
        if now.duration_since(*t.logged.get_or_insert(now)).as_secs() < 5 {
            return None;
        }
        t.logged = Some(now);
        let line = line(&t.frames);
        t.frames.clear();
        line
    });
    if let Some(line) = line {
        let [waits, raised] = crate::copyboost::counts();
        let [left, card, waited] = crate::lateupload::counts();
        tracing::info!(
            "stages of the submitting thread, ms a frame (change; link with the frame's change): {line}; hurried in 5 s: \
             {raised} copying threads in {waits} waits; copies left to the card in {left} takes ({card} waits of its \
             queues), {waited} takes waited for"
        );
    }
}

fn line(frames: &[(f64, [f64; PLACES])]) -> Option<String> {
    let n = frames.len();
    if n < 8 {
        return None;
    }
    let change = |of: &dyn Fn(&(f64, [f64; PLACES])) -> f64| -> Vec<f64> { frames.windows(2).map(|w| of(&w[1]) - of(&w[0])).collect() };
    let whole = change(&|f| f.0);
    let mean_abs = |v: &[f64]| v.iter().map(|x| x.abs()).sum::<f64>() / v.len() as f64;
    let square = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut out = format!("frame {:.1} ({:.1})", frames.iter().map(|f| f.0).sum::<f64>() / n as f64, mean_abs(&whole));
    let mut places: Vec<_> = (0..PLACES).map(|p| (frames.iter().map(|f| f.1[p]).sum::<f64>() / n as f64, p)).collect();
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ms, p) in places.into_iter().filter(|p| p.0 >= 0.1) {
        let own = change(&|f| f.1[p]);
        let sizes = square(&own) * square(&whole);
        let link = if sizes > 0.0 { own.iter().zip(&whole).map(|(a, b)| a * b).sum::<f64>() / sizes } else { 0.0 };
        out += &format!(", {} {ms:.1} ({:.1}; {link:+.2})", NAMES[p], mean_abs(&own));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_that_makes_frames_uneven_shows() {
        let frames: Vec<_> = (0..40)
            .map(|i| {
                let mut places = [0.0; PLACES];
                places[6] = if i % 2 == 0 { 5.0 } else { 9.0 };
                places[14] = 3.0;
                (50.0 + places[6], places)
            })
            .collect();
        assert_eq!(line(&frames).unwrap(), "frame 57.0 (4.0), steps 7.0 (4.0; +1.00), execute 3.0 (0.0; +0.00)");
        assert!(line(&frames[..5]).is_none());
    }

    #[test]
    fn places_go_on_where_they_were_left() {
        assert_eq!(go(Some(17)), None);
        let outer = go(Some(0));
        assert_eq!(outer, Some(17));
        assert_eq!(go(Some(6)), Some(0));
        assert_eq!(go(outer), Some(6));
        assert_eq!(go(None), Some(17));
    }
}
