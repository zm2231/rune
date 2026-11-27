//! A frame only a loop asked for: a spinner's next dot, a shimmer's next step. The runtime
//! samples the loops into the instances they drew and nothing else runs (`Runtime::loop_step`:
//! no poll, view, layout or paint), and the window redraws and presents only where they draw
//! (`Renderer::arm_loop`). Anything that reached the window since its last frame (input, a
//! request, an assistive client's action) makes the next one an ordinary frame, so nothing
//! waits behind a loop. An app wake or a due timer runs the app's poll first, and only a poll
//! that changed something takes an ordinary frame.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::window) enum LoopFrame {
    #[default]
    Loops,
    Woken,
    Touched,
}

impl LoopFrame {
    /// Something other than the window's own frames or an app wake reached it.
    pub(in crate::window) fn touched(&mut self) { *self = LoopFrame::Touched; }

    pub(in crate::window) fn woke(&mut self) {
        if *self == LoopFrame::Loops { *self = LoopFrame::Woken; }
    }

    pub(in crate::window) fn take(&mut self) -> LoopFrame { std::mem::take(self) }

    /// A frame begins: whether a loop-only step may stand for it. Counts afresh.
    #[cfg(test)]
    pub(in crate::window) fn only_loops(&mut self) -> bool { self.take() != LoopFrame::Touched }

    /// Only its loops or an app wake asked for the frame to come, so far; doesn't count afresh.
    #[cfg(target_os = "macos")]
    pub(in crate::window) fn untouched(&self) -> bool { *self != LoopFrame::Touched }
}

/// Host conditions that allow a frame woken only by loops to run `Runtime::loop_step` and
/// `Renderer::arm_loop` instead of an ordinary full frame (Windows, macOS, and Linux).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::window) struct LoopGate {
    pub(in crate::window) untouched: bool,
    pub(in crate::window) app_wake_pending: bool,
    pub(in crate::window) hidden: bool,
    pub(in crate::window) live_resize: bool,
    pub(in crate::window) tracing: bool,
    pub(in crate::window) window_frame_pending: bool,
    pub(in crate::window) frame_moving: bool,
    pub(in crate::window) compositor_animating: bool,
    pub(in crate::window) native_blocking: bool,
}

impl LoopGate {
    /// Whether this frame may take the loop-only fast path.
    pub(in crate::window) fn allowed(self) -> bool {
        self.untouched
            && !self.app_wake_pending
            && !self.hidden
            && !self.live_resize
            && !self.tracing
            && !self.window_frame_pending
            && !self.frame_moving
            && !self.compositor_animating
            && !self.native_blocking
    }
}

/// frame-profile, `RUNE_MISS_LOOP_FRAMES=<n>`: this loop-only frame is the nth since the last
/// forced miss, and acts as if its drawable never came (a diagnostic).
#[cfg(feature = "frame-profile")]
pub(in crate::window) fn forced_miss() -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    static EVERY: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let every = *EVERY.get_or_init(|| rune_core::env::var("RUNE_MISS_LOOP_FRAMES").and_then(|v| v.parse().ok()).unwrap_or(0));
    every > 0 && SEEN.fetch_add(1, Ordering::Relaxed) % every == every - 1
}

#[cfg(test)]
#[path = "loop_frame_tests.rs"]
mod tests;
