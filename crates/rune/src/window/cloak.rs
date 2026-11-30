//! When a cloaked Windows window comes on screen (`platform::win32::cloak`), as a state machine
//! with no Windows calls, so every platform's tests run it.
//!
//! A show cloaks the window until a frame covers it. A CPU frame or a handed-over surface covers
//! it at once. A GPU frame covers it only once the GPU has finished it, which on a busy shared
//! device (another window's work queued ahead, a software adapter) can take a second: the cloak
//! asks, without waiting, whether the GPU is done. Then the compositor still has to take the
//! frame, which the swap chain's statistics report. However long either takes, the window comes
//! on screen by the deadline its show set, painted with its background if no frame is up.

use std::time::{Duration, Instant};

/// How long a finished frame may take to reach the screen before the window shows without it.
pub(crate) const LANDING: Duration = Duration::from_millis(100);

/// How often the cloak asks again whether the GPU finished the frame, or the compositor shows it.
pub(crate) const CHECK: Duration = Duration::from_millis(4);

/// Whether DWM keeps the window off screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CloakState {
    /// On screen with a frame (or hidden the ordinary way).
    #[default]
    Lifted,
    /// Cloaked until a frame covers it, or `until` at the latest; `activate` when it takes the
    /// focus as it comes on screen.
    Held { until: Instant, activate: bool },
    /// Cloaked with a GPU frame presented, until the GPU finishes it (`frame` names it), or
    /// `until`; `present` is the swap chain's count for it, when it keeps one, and `check` when
    /// to ask again.
    Rendering { until: Instant, check: Instant, frame: u32, present: Option<u32>, activate: bool },
    /// Cloaked with its frame finished on the GPU, until the compositor shows `present`, or
    /// `until`; `check` is when to ask again.
    Landing { until: Instant, check: Instant, present: u32, activate: bool },
    /// On screen before a frame covers it, painted with `background` (8-bit sRGB) until one does.
    Bare { background: [u8; 3] },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CloakEvent {
    /// Shown before its frame: cloak until `until` at the latest, then activate it if asked.
    Hold { until: Instant, activate: bool },
    /// Making the GPU took part of the wait: give up at `until` instead.
    Extend { until: Instant },
    /// A frame that covers the window landed (a CPU frame, a handed-over surface).
    Lift,
    /// GPU frame `frame` was presented at `now`; `present` is the swap chain's count for it.
    Presented { now: Instant, frame: u32, present: Option<u32> },
    /// The GPU finished frame `frame` (the answer to a `Presented`), seen at `now`.
    Finished { now: Instant, frame: u32 },
    /// The compositor shows the landing frame.
    Landed,
    /// It hid: off without taking the focus.
    Hidden,
    /// The loop turned at `now`, with the window's opaque `background` as it is now (none for a
    /// transparent window, which shows as it is).
    Tick { now: Instant, background: Option<[u8; 3]> },
}

/// Why a window came on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reveal {
    /// A CPU frame or a handed-over surface covers it.
    Covered,
    /// The compositor showed its GPU frame.
    Landed,
    /// Its GPU frame finished, and the swap chain keeps no count to wait on.
    Finished,
    /// Its deadline passed: it shows as it is (a transparent window).
    GaveUp,
    /// It hid.
    Hidden,
}

/// What a cloak transition asks DWM and the window's painting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloakEffect {
    None,
    Cloak,
    /// Uncloak, and activate the window when the cloak was asked to.
    Uncloak { activate: bool, why: Reveal },
    /// Uncloak with no frame up: paint `background` wherever the window shows until one is.
    ShowBare { activate: bool, background: [u8; 3] },
    /// The background changed while bare: paint the new one.
    Repaint { background: [u8; 3] },
    /// A frame covers a bare window, or it hid: stop painting the background.
    Clothe,
}

impl CloakEffect {
    /// Whether the window came on screen showing no frame of this show, painted or as it is.
    /// Whatever it presented while cloaked, its next frame must be presented whole while it is
    /// on screen: until one is, the window may show the compositor's white.
    pub(crate) fn shows_gpu_window(self) -> bool {
        matches!(self, CloakEffect::ShowBare { .. } | CloakEffect::Uncloak { why: Reveal::Landed | Reveal::Finished | Reveal::GaveUp, .. })
    }
}

impl CloakState {
    pub(crate) fn step(self, event: CloakEvent) -> (CloakState, CloakEffect) {
        use CloakEvent as E;
        use CloakState as S;
        match (self, event) {
            (S::Lifted, E::Hold { until, activate }) => (S::Held { until, activate }, CloakEffect::Cloak),
            (S::Held { activate: was, .. }, E::Hold { until, activate }) => (S::Held { until, activate: was || activate }, CloakEffect::None),
            (S::Rendering { until, check, frame, present, activate: was }, E::Hold { activate, .. }) => (S::Rendering { until, check, frame, present, activate: was || activate }, CloakEffect::None),
            (S::Landing { until, check, present, activate: was }, E::Hold { activate, .. }) => (S::Landing { until, check, present, activate: was || activate }, CloakEffect::None),
            (S::Held { activate, .. }, E::Extend { until }) => (S::Held { until, activate }, CloakEffect::None),
            (S::Held { activate, .. } | S::Rendering { activate, .. } | S::Landing { activate, .. }, E::Lift) => (S::Lifted, CloakEffect::Uncloak { activate, why: Reveal::Covered }),
            (S::Held { until, activate }, E::Presented { now, frame, present }) => (S::Rendering { until, check: now + CHECK, frame, present, activate }, CloakEffect::None),
            (S::Rendering { until, frame, present, activate, .. }, E::Finished { now, frame: done }) if done == frame => match present {
                Some(present) => (S::Landing { until: until.min(now + LANDING), check: now + CHECK, present, activate }, CloakEffect::None),
                None => (S::Lifted, CloakEffect::Uncloak { activate, why: Reveal::Finished }),
            },
            (S::Landing { activate, .. }, E::Landed) => (S::Lifted, CloakEffect::Uncloak { activate, why: Reveal::Landed }),
            (S::Held { .. } | S::Rendering { .. } | S::Landing { .. }, E::Hidden) => (S::Lifted, CloakEffect::Uncloak { activate: false, why: Reveal::Hidden }),
            (S::Held { until, activate } | S::Rendering { until, activate, .. } | S::Landing { until, activate, .. }, E::Tick { now, background }) if until <= now => match background {
                Some(background) => (S::Bare { background }, CloakEffect::ShowBare { activate, background }),
                None => (S::Lifted, CloakEffect::Uncloak { activate, why: Reveal::GaveUp }),
            },
            (S::Rendering { until, check, frame, present, activate }, E::Tick { now, .. }) if check <= now => (S::Rendering { until, check: now + CHECK, frame, present, activate }, CloakEffect::None),
            (S::Landing { until, check, present, activate }, E::Tick { now, .. }) if check <= now => (S::Landing { until, check: now + CHECK, present, activate }, CloakEffect::None),
            (S::Bare { background: was }, E::Tick { background: Some(background), .. }) if was != background => (S::Bare { background }, CloakEffect::Repaint { background }),
            (S::Bare { .. }, E::Tick { background: None, .. }) => (S::Lifted, CloakEffect::Clothe),
            (S::Bare { .. }, E::Lift | E::Presented { .. } | E::Hidden) => (S::Lifted, CloakEffect::Clothe),
            (state, _) => (state, CloakEffect::None),
        }
    }

    /// When the window next asks the GPU or the compositor about its frame, or shows without it.
    pub(crate) fn deadline(self) -> Option<Instant> {
        match self {
            CloakState::Held { until, .. } => Some(until),
            CloakState::Rendering { until, check, .. } | CloakState::Landing { until, check, .. } => Some(until.min(check)),
            CloakState::Lifted | CloakState::Bare { .. } => None,
        }
    }

    /// Whether a `Tick` at `now` would show the window painted with its background: its deadline
    /// passed, or it is bare.
    pub(crate) fn paints_at(self, now: Instant) -> bool {
        match self {
            CloakState::Held { until, .. } | CloakState::Rendering { until, .. } | CloakState::Landing { until, .. } => until <= now,
            CloakState::Bare { .. } => true,
            CloakState::Lifted => false,
        }
    }

    pub(crate) fn due(self, now: Instant) -> bool {
        self.deadline().is_some_and(|due| due <= now) || matches!(self, CloakState::Bare { .. })
    }
}

/// Counts wrap.
pub(crate) fn counted(present_count: u32, present: u32) -> bool {
    present_count.wrapping_sub(present) as i32 >= 0
}

#[cfg(test)]
#[path = "cloak_tests.rs"]
mod tests;
