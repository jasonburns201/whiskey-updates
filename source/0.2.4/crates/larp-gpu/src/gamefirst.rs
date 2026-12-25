//! Ours (`LARP_GAME_FIRST=1`): when the processor is full, Windows gives the
//! game its turn before the other programs that are open. The whole process
//! goes one class up (above normal, not high): which thread of the game comes
//! first among its own, and on which core each may run, stays as it was.
//! Off unless asked for: another program that needs the processor at the same
//! moment (a video call, a recording) gets less of it.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, NORMAL_PRIORITY_CLASS, SetPriorityClass,
};

static NOW: AtomicU32 = AtomicU32::new(NORMAL_PRIORITY_CLASS);

fn wanted(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

/// Once, before the title runs.
pub fn start() {
    if wanted(std::env::var("LARP_GAME_FIRST").ok().as_deref()) {
        set(true);
        tracing::info!("the game comes before other programs when the processor is full (LARP_GAME_FIRST)");
    }
}

pub(crate) fn set(first: bool) {
    let class = if first { ABOVE_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };
    if NOW.swap(class, Relaxed) == class {
        return;
    }
    // SAFETY: the process's own handle and a documented class.
    if unsafe { SetPriorityClass(GetCurrentProcess(), class) } == 0 {
        tracing::warn!(error = %std::io::Error::last_os_error(), "the process's priority class could not be set");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_yes_turns_it_on() {
        assert!(wanted(Some(" 1 ")) && wanted(Some("on")));
        assert!(!wanted(None) && !wanted(Some("")) && !wanted(Some("0")) && !wanted(Some("high")));
    }
}
