//! `LAB_TIMINGS=1`: each window's compositor logs on stderr, timed from the process's start as
//! launch marks and `RUNE_CLOAK_LOG` lines are, when it builds its GPU resources and how long
//! that takes, its first render and every render slower than `SLOW`, so a window's first frame
//! shows what the compositor spent of it.

use std::sync::OnceLock;
use std::time::Duration;

pub const SLOW: Duration = Duration::from_millis(50);

/// Whether `LAB_TIMINGS` asks for the lines: without it the compositor times nothing.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| rune::env::var("LAB_TIMINGS").is_some_and(|v| v != "0"))
}

pub fn line(window: &str, what: &str) {
    let Some(age) = rune::process_age() else { return };
    eprintln!("lab-gfx {window} t={:.3}s {what}", age.as_secs_f64());
}
