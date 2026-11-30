//! `RUNE_CLOAK_LOG=1`: each step of a window's way on screen, on stderr, timed from the show:
//! the show, each frame it presents, when the GPU finishes them, each look at the swap chain's
//! statistics and DWM's composition count, the uncloak and why, and the first presents after it
//! with when the GPU finished each.

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};

use crate::window::cloak::{CloakEffect, Reveal};

use super::Statistics;

/// Presents after an uncloak that are logged.
const AFTER: u8 = 3;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RUNE_CLOAK_LOG").is_some_and(|v| v != "0"))
}

fn origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(crate::time::now)
}

/// One window's show cycle, as logged.
#[derive(Default)]
pub(super) struct Trace {
    shown: Cell<Option<Instant>>,
    after: Cell<u8>,
}

/// What a line names: the window and the time since its show.
#[derive(Clone, Copy)]
pub(crate) struct Stamp {
    hwnd: usize,
    shown: Instant,
}

impl Stamp {
    pub(crate) fn line(self, what: &str) {
        let now = crate::time::now();
        eprintln!(
            "rune-cloak {:#x} t={:.3}s +{:.1}ms {what}",
            self.hwnd,
            now.saturating_duration_since(origin()).as_secs_f64(),
            now.saturating_duration_since(self.shown).as_secs_f64() * 1e3,
        );
    }
}

impl Trace {
    fn stamp(&self, hwnd: usize) -> Option<Stamp> {
        if !on() { return None; }
        self.shown.get().map(|shown| Stamp { hwnd, shown })
    }

    pub(super) fn show(&self, hwnd: usize, until: Instant) {
        if !on() { return; }
        origin();
        let now = crate::time::now();
        self.shown.set(Some(now));
        self.after.set(0);
        Stamp { hwnd, shown: now }.line(&format!("show, gives up at +{:.0}ms", until.saturating_duration_since(now).as_secs_f64() * 1e3));
    }

    /// Logs a present and returns the stamp its GPU finish is logged with, while the cycle is
    /// logged: cloaked, or among the first presents after the uncloak.
    pub(super) fn present(&self, hwnd: usize, cloaked: bool, frame: Option<u32>, present: Option<u32>) -> Option<Stamp> {
        let stamp = self.stamp(hwnd)?;
        let count = present.map_or_else(|| "no count".to_owned(), |p| format!("present {p}"));
        if cloaked {
            stamp.line(&format!("presented cloaked{} ({count})", frame.map_or_else(String::new, |f| format!(" frame {f}"))));
            return Some(stamp);
        }
        let after = self.after.get();
        if after == 0 || after > AFTER { return None; }
        self.after.set(after + 1);
        stamp.line(&format!("presented {after} after uncloak ({count})"));
        Some(stamp)
    }

    pub(super) fn statistics(&self, hwnd: usize, present: u32, statistics: Result<Statistics, i32>) {
        let Some(stamp) = self.stamp(hwnd) else { return };
        let dwm = dwm_frame().map_or_else(|| "unknown".to_owned(), |f| f.to_string());
        match statistics {
            Ok(s) => stamp.line(&format!(
                "statistics: present {} of {present} (refresh {}, sync refresh {}), dwm frame {dwm}",
                s.present_count, s.present_refresh, s.sync_refresh,
            )),
            Err(hr) => stamp.line(&format!("statistics failed {:#010x} (want present {present}), dwm frame {dwm}", hr as u32)),
        }
    }

    pub(super) fn step(&self, hwnd: usize, what: &str) {
        if let Some(stamp) = self.stamp(hwnd) { stamp.line(what); }
    }

    pub(super) fn effect(&self, hwnd: usize, effect: CloakEffect) {
        let Some(stamp) = self.stamp(hwnd) else { return };
        let what = match effect {
            CloakEffect::Uncloak { why: Reveal::Covered, .. } => "uncloaked: covered by a CPU frame or handed-over surface".to_owned(),
            CloakEffect::Uncloak { why: Reveal::Landed, .. } => "uncloaked: landed, statistics show the present".to_owned(),
            CloakEffect::Uncloak { why: Reveal::Finished, .. } => "uncloaked: gpu finished, no present count".to_owned(),
            CloakEffect::Uncloak { why: Reveal::GaveUp, .. } => "uncloaked: gave up, transparent".to_owned(),
            CloakEffect::Uncloak { why: Reveal::Hidden, .. } => "uncloaked: hidden".to_owned(),
            CloakEffect::ShowBare { background: [r, g, b], .. } => format!("uncloaked: gave up, bare rgb({r},{g},{b})"),
            CloakEffect::Clothe => "bare painting stops".to_owned(),
            CloakEffect::None | CloakEffect::Cloak | CloakEffect::Repaint { .. } => return,
        };
        stamp.line(&what);
        if effect.shows_gpu_window() { self.after.set(1); }
    }
}

/// DWM's count of composed frames: whether it composed at all while the window waited.
fn dwm_frame() -> Option<u64> {
    // SAFETY: fills one DWM_TIMING_INFO whose size it is given; a null window asks for the
    // desktop's composition.
    unsafe {
        let mut info: DWM_TIMING_INFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<DWM_TIMING_INFO>() as u32;
        (DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut info) >= 0).then_some(info.cFrame)
    }
}
