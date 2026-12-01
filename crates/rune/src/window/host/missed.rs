use crate::time::Instant;
use crate::window::surface::{Backoff, BackoffEffect, BackoffEvent, Missed, Presented, SurfaceRetries};

/// Window-neutral miss state passed to [`apply_missed_core`] by [`Host::missed_frame`](super::Host::missed_frame) and
/// unit tests.
pub(super) struct MissState<'a> {
    pub(super) app: &'a mut dyn super::WindowApp,
    pub(super) clipboard: &'a crate::clipboard::Client,
    pub(super) reports: &'a mut crate::frame::encoded::FrameReports,
    pub(super) presented: &'a mut Option<Presented>,
    pub(super) backoff: &'a mut Backoff,
    pub(super) surface_ok: &'a mut bool,
}

/// Window-neutral miss accounting shared by [`Host::missed_frame`](super::Host::missed_frame) and unit tests: clears the
/// cached presented frame, marks the surface unconfigured when needed, advances backoff, steps
/// `covered_wake` iff this frame has not already stepped, flushes the clipboard, and reports a
/// skipped frame.
pub(super) fn apply_missed_core(
    state: MissState<'_>,
    missed: Missed,
    paced: bool,
    stepped: bool,
    now: Instant,
) -> crate::machine::Effects<BackoffEffect> {
    if missed == Missed::Unconfigured { *state.surface_ok = false; }
    *state.presented = None;
    let effects = state.backoff.step(BackoffEvent::Missed { missed, paced, now });
    // What this frame would have run still runs, without drawing (`covered_step`). Misses
    // come at the retry's pace, not the display's.
    if !stepped { state.app.covered_wake(); }
    state.clipboard.flush_core(state.app.rt_mut());
    crate::haptics::flush_live(state.app.rt_mut(), false);
    state.reports.skipped();
    effects
}

/// Outcome of settling a frame whose GPU device was lost during submission or presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LostPresent {
    Retry,
    GiveUp,
}

/// Window-neutral accounting when `gpu.is_lost()` is already true after `submit_and_present`:
/// invalidates the surface and cached presentation, marks the host idle, reports a skipped frame,
/// and either arms a bounded backoff retry or reports `GiveUp` once `SurfaceRetries` is exhausted.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_lost_present_core(
    surface_retries: &SurfaceRetries,
    policy: crate::gpu::fallback::Policy,
    software_available: bool,
    surface_ok: &mut bool,
    presented: &mut Option<Presented>,
    backoff: &mut Backoff,
    reports: &mut crate::frame::encoded::FrameReports,
    idle: &mut bool,
    now: Instant,
) -> LostPresent {
    *surface_ok = false;
    *presented = None;
    *idle = true;
    reports.skipped();
    match surface_retries.loss_retry(now, policy, software_available) {
        Some(at) => {
            let _ = backoff.step(BackoffEvent::At(at));
            LostPresent::Retry
        }
        None => LostPresent::GiveUp,
    }
}
