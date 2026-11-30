//! A window's first frame and its reveals, as one machine: whether the last completed frame holds
//! the current state, the reveal that waits on one, whether the first frame has been reported,
//! and when `on_ready` runs. OpenCode Desktop keeps a new window hidden until its content is
//! ready, or a timeout shows it anyway (`packages/desktop/src/main/windows/reveal-machine.ts`:
//! `loading` → `content-ready` → `shown`, `REVEAL_TIMEOUT_MS`).
//!
//! A reveal requested before the hidden frame completes is held behind the fence, as is a
//! reveal of cached pixels older than the state. Hiding cancels that intent, including when the
//! GPU frame completes later. `on_ready` runs at the first frame, or at its fallback when there is
//! none to wait for: the window is covered, occluded or hidden, or no frame came within
//! `READY_FALLBACK` of opening. A frame the GPU is still finishing is one to wait for.
//!
//! A presented frame counts once the GPU has finished it. The UI thread doesn't wait for that:
//! the device is shared, so on a software adapter another window's queued work can hold it for
//! seconds. The frame is `Finishing` while the GPU works, and the host asks, without waiting,
//! whether the GPU got to it (`FinishedFlag`): at once when the GPU's completion wakes the
//! window, and otherwise sooner at first and then less often, for a device nothing else polls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use crate::machine::{Attempt, Effects, Seq};
use crate::render::Gpu;
use crate::time::Instant;

/// How long a hidden frame may prepare before the reveal shows the cached one (a launcher's
/// first frame reports instead).
const PREPARE_FOR: Duration = Duration::from_secs(2);

/// How soon the host first asks whether the GPU finished a presented frame.
const FIRST_CHECK: Duration = Duration::from_millis(4);

/// How long it waits between asks at most, while the GPU stays busy.
const MAX_CHECK: Duration = Duration::from_millis(64);

/// Whether a completed frame holds the window's current state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Frame {
    /// No completed frame holds the current state.
    Stale,
    /// A hidden frame is being prepared: tried again at `retry`, given up at `until`.
    Preparing { retry: Instant, until: Instant },
    /// A frame of the current state was presented, and the GPU hasn't been seen to finish it:
    /// `attempt` names it, `check` is when the host asks again and `wait` how long it waited
    /// last. `preparing` is the preparation it belongs to, whose give-up still holds, but whose
    /// retries don't draw while the GPU works on the frame.
    Finishing { attempt: Attempt, check: Instant, wait: Duration, preparing: Option<(Instant, Instant)> },
    /// The GPU finished a frame of the current state. `preparing` is the preparation it ended,
    /// until the host lands the frame (`Complete`).
    Drawn { preparing: Option<(Instant, Instant)> },
}

/// Whether a reveal waits for the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reveal {
    Idle,
    Wanted,
}

/// Whether the window's first frame has been reported (`WindowHandle::is_ready`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Notice {
    Owed,
    Sent,
}

/// When `on_ready` runs, once per native window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OnReady {
    /// It waits for the first frame, or for `fallback` when no frame may come.
    Waiting { fallback: Option<Instant> },
    Ran,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::window) struct FirstFrame {
    frame: Frame,
    reveal: Reveal,
    notice: Notice,
    on_ready: OnReady,
    attempts: Seq,
}

impl Default for FirstFrame {
    fn default() -> Self {
        FirstFrame {
            frame: Frame::Stale,
            reveal: Reveal::Idle,
            notice: Notice::Owed,
            on_ready: OnReady::Waiting { fallback: None },
            attempts: Seq::default(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum FirstFrameEvent {
    /// A hidden frame starts preparing at `now` (a launcher's first, or a reveal's refresh).
    Prepare { now: Instant },
    /// The host brings the next try forward to `retry` while the frame prepares.
    Retry { retry: Instant },
    /// A reveal: the state changed since the cached frame (`stale`), and whether it shows
    /// already.
    RequestReveal { stale: bool, visible: bool, now: Instant },
    Hide,
    /// The preparation's give-up time passed.
    Expire,
    /// A frame of the current state was presented at `now`; the host doesn't know whether the
    /// GPU finished it.
    Presented { now: Instant },
    /// The host asked at `now` whether the GPU finished the presented frame: `finished` names
    /// the attempt it finished, if it has.
    Checked { finished: Option<Attempt>, now: Instant },
    /// The presented frame won't finish on the device the window draws with: it was lost or
    /// replaced.
    Lost,
    /// The GPU finished a frame.
    GpuDone,
    /// The host lands the finished frame.
    Complete,
    /// The first frame was reported.
    Notified,
    /// A frame went by undrawn at `now` because the window isn't on screen.
    Skipped { now: Instant },
    /// `on_ready` is taken.
    TakeReady,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FirstFrameEffect {
    /// Show the frame now (the cached one, or the one just landed).
    Show,
    /// Run `on_ready`.
    RunOnReady,
    /// Ask the GPU to say when it finishes the frame just presented, as `attempt`
    /// (`FinishedFlag::arm`).
    Ask { attempt: Attempt },
}

impl FirstFrame {
    /// A window opened at `now`.
    pub(in crate::window) fn opened(now: Instant) -> Self {
        FirstFrame { on_ready: OnReady::Waiting { fallback: Some(now + crate::window::surface::win::READY_FALLBACK) }, ..FirstFrame::default() }
    }

    pub(super) fn step(&mut self, event: FirstFrameEvent) -> Effects<FirstFrameEffect> {
        use FirstFrameEffect::*;
        match event {
            FirstFrameEvent::Prepare { now } => {
                let preparing = (now, now + PREPARE_FOR);
                self.frame = match self.frame {
                    Frame::Drawn { .. } => Frame::Drawn { preparing: Some(preparing) },
                    Frame::Finishing { attempt, check, wait, .. } => Frame::Finishing { attempt, check, wait, preparing: Some(preparing) },
                    Frame::Stale | Frame::Preparing { .. } => Frame::Preparing { retry: preparing.0, until: preparing.1 },
                };
                Effects::none()
            }
            FirstFrameEvent::Retry { retry } => {
                self.frame = match self.frame {
                    Frame::Preparing { until, .. } => Frame::Preparing { retry, until },
                    Frame::Drawn { preparing: Some((_, until)) } => Frame::Drawn { preparing: Some((retry, until)) },
                    Frame::Finishing { attempt, check, wait, preparing: Some((_, until)) } => Frame::Finishing { attempt, check, wait, preparing: Some((retry, until)) },
                    frame => frame,
                };
                Effects::none()
            }
            FirstFrameEvent::RequestReveal { visible: true, .. } => Effects::one(Show),
            FirstFrameEvent::RequestReveal { stale, visible: false, now } => {
                if stale { self.unready(); }
                if self.ready() { return Effects::one(Show); }
                self.reveal = Reveal::Wanted;
                if self.deadline().is_none() { self.step(FirstFrameEvent::Prepare { now }); }
                Effects::none()
            }
            FirstFrameEvent::Hide => {
                // After readiness, a cancelled refresh keeps the cached frame and stops retrying.
                self.reveal = Reveal::Idle;
                if self.notice == Notice::Sent { self.frame = Frame::Drawn { preparing: None }; }
                Effects::none()
            }
            FirstFrameEvent::Expire => {
                // The first frame stays hidden (the host reports it); a refresh reveals the
                // cached frame rather than nothing.
                self.frame = match self.frame {
                    Frame::Preparing { .. } | Frame::Finishing { preparing: Some(_), .. } => Frame::Stale,
                    Frame::Drawn { .. } => Frame::Drawn { preparing: None },
                    frame @ (Frame::Stale | Frame::Finishing { preparing: None, .. }) => frame,
                };
                if self.notice == Notice::Owed { return Effects::none(); }
                self.frame = Frame::Drawn { preparing: None };
                self.take_reveal()
            }
            FirstFrameEvent::Presented { now } => {
                let preparing = match self.frame {
                    Frame::Stale => None,
                    Frame::Preparing { retry, until } => Some((retry, until)),
                    Frame::Finishing { .. } | Frame::Drawn { .. } => return Effects::none(),
                };
                let attempt = self.attempts.next();
                self.frame = Frame::Finishing { attempt, check: now + FIRST_CHECK, wait: FIRST_CHECK, preparing };
                Effects::one(Ask { attempt })
            }
            FirstFrameEvent::Checked { finished, now } => {
                self.frame = match self.frame {
                    Frame::Finishing { attempt, preparing, .. } if finished == Some(attempt) => Frame::Drawn { preparing },
                    Frame::Finishing { attempt, wait, preparing, .. } => {
                        let wait = (wait * 2).min(MAX_CHECK);
                        Frame::Finishing { attempt, check: now + wait, wait, preparing }
                    }
                    frame => frame,
                };
                Effects::none()
            }
            FirstFrameEvent::Lost => {
                self.unready();
                Effects::none()
            }
            FirstFrameEvent::GpuDone => {
                self.frame = match self.frame {
                    Frame::Stale => Frame::Drawn { preparing: None },
                    Frame::Preparing { retry, until } => Frame::Drawn { preparing: Some((retry, until)) },
                    Frame::Finishing { preparing, .. } => Frame::Drawn { preparing },
                    drawn @ Frame::Drawn { .. } => drawn,
                };
                Effects::none()
            }
            FirstFrameEvent::Complete => {
                self.frame = Frame::Drawn { preparing: None };
                self.take_reveal()
            }
            FirstFrameEvent::Notified => {
                self.notice = Notice::Sent;
                Effects::none()
            }
            FirstFrameEvent::Skipped { now } => {
                if let OnReady::Waiting { fallback } = &mut self.on_ready {
                    *fallback = Some(fallback.map_or(now, |at| at.min(now)));
                }
                Effects::none()
            }
            FirstFrameEvent::TakeReady => match std::mem::replace(&mut self.on_ready, OnReady::Ran) {
                OnReady::Waiting { .. } => Effects::one(RunOnReady),
                OnReady::Ran => Effects::none(),
            },
        }
    }

    fn unready(&mut self) {
        self.frame = match self.frame {
            Frame::Drawn { preparing: Some((retry, until)) } => Frame::Preparing { retry, until },
            Frame::Drawn { preparing: None } | Frame::Finishing { preparing: None, .. } => Frame::Stale,
            Frame::Finishing { preparing: Some((retry, until)), .. } => Frame::Preparing { retry, until },
            frame => frame,
        };
    }

    fn take_reveal(&mut self) -> Effects<FirstFrameEffect> {
        match std::mem::replace(&mut self.reveal, Reveal::Idle) {
            Reveal::Wanted => Effects::one(FirstFrameEffect::Show),
            Reveal::Idle => Effects::none(),
        }
    }

    fn shows(effects: Effects<FirstFrameEffect>) -> bool { effects.into_iter().any(|e| e == FirstFrameEffect::Show) }

    /// A completed frame holds the current state.
    pub(in crate::window) fn ready(&self) -> bool { matches!(self.frame, Frame::Drawn { .. }) }
    /// (next retry, give up) while a hidden frame prepares.
    pub(in crate::window) fn deadline(&self) -> Option<(Instant, Instant)> {
        match self.frame {
            Frame::Stale => None,
            Frame::Preparing { retry, until } => Some((retry, until)),
            Frame::Finishing { preparing, .. } => preparing.map(|(_, until)| (until, until)),
            Frame::Drawn { preparing } => preparing,
        }
    }
    /// When the host next asks whether the GPU finished the presented frame (`check`).
    pub(in crate::window) fn check_at(&self) -> Option<Instant> {
        match self.frame {
            Frame::Finishing { check, .. } => Some(check),
            Frame::Stale | Frame::Preparing { .. } | Frame::Drawn { .. } => None,
        }
    }
    /// A reveal waits for the frame.
    pub(in crate::window) fn revealing(&self) -> bool { self.reveal == Reveal::Wanted }
    /// The first frame has been reported.
    pub(in crate::window) fn notified(&self) -> bool { self.notice == Notice::Sent }

    /// A frame went by undrawn because the window isn't on screen, which may last until it is
    /// uncovered: `on_ready` stops waiting for a drawn one.
    pub(in crate::window) fn skipped(&mut self, now: Instant) { self.step(FirstFrameEvent::Skipped { now }); }
    /// When `on_ready` runs without a first frame, until it has run. None while the GPU works on
    /// a presented frame: that frame runs it when it finishes, or, given up, gives the fallback
    /// back.
    pub(in crate::window) fn ready_deadline(&self) -> Option<Instant> {
        match (self.on_ready, self.frame) {
            (OnReady::Waiting { .. }, Frame::Finishing { .. }) | (OnReady::Ran, _) => None,
            (OnReady::Waiting { fallback }, _) => fallback,
        }
    }
    /// `on_ready` is owed without a first frame.
    pub(in crate::window) fn ready_due(&self, now: Instant) -> bool { self.ready_deadline().is_some_and(|at| at <= now) }
    /// Takes the first `on_ready`: true once per native window.
    pub(in crate::window) fn take_ready(&mut self) -> bool { !self.step(FirstFrameEvent::TakeReady).is_empty() }
    /// Whether to show the cached frame now. One already on screen shows at once; its next
    /// frame (or retry) draws a stale state, with no first-frame deadline.
    pub(in crate::window) fn request_reveal(&mut self, stale: bool, visible: bool, now: Instant) -> bool {
        Self::shows(self.step(FirstFrameEvent::RequestReveal { stale, visible, now }))
    }
    /// After readiness, a canceled refresh keeps the cached frame and stops retrying.
    pub(in crate::window) fn hide(&mut self) { self.step(FirstFrameEvent::Hide); }
    /// The drawable deadline passed. The first frame stays hidden (the host reports it); a
    /// refresh returns whether to reveal the cached frame rather than nothing.
    pub(in crate::window) fn expire(&mut self) -> bool { Self::shows(self.step(FirstFrameEvent::Expire)) }
    /// A hidden frame that got no drawable leaves the cached one stale. A preparation's deadline
    /// retries it; otherwise the host waits, and backs off (`Backoff`).
    pub(in crate::window) fn missed(&mut self) { self.unready(); }
    /// A hidden frame is prepared from `now`.
    pub(in crate::window) fn prepare(&mut self, now: Instant) { self.step(FirstFrameEvent::Prepare { now }); }
    /// The host brings the next try forward while the frame prepares.
    pub(in crate::window) fn retry_at(&mut self, retry: Instant) { self.step(FirstFrameEvent::Retry { retry }); }
    /// The GPU finished the frame it presents.
    pub(in crate::window) fn gpu_done(&mut self) { self.step(FirstFrameEvent::GpuDone); }
    /// A frame of the current state was presented at `now` on `gpu`, which may still be working
    /// on it: arms `finished` for it when it is the one the window waits on, and `wake` runs
    /// once the GPU finishes it.
    pub(in crate::window) fn presented(&mut self, now: Instant, gpu: &Arc<Gpu>, finished: &mut FinishedFlag, wake: impl FnOnce() + Send + 'static) {
        for effect in self.step(FirstFrameEvent::Presented { now }) {
            if let FirstFrameEffect::Ask { attempt } = effect { *finished = FinishedFlag::arm(gpu, attempt, wake); return; }
        }
    }
    /// The host asked at `now` whether `gpu`, the device the window draws with, finished the
    /// presented frame: true when it had, and the window has its frame. A frame presented on
    /// another device, one since replaced, is given up (`lost`).
    pub(in crate::window) fn check(&mut self, gpu: &Arc<Gpu>, finished: &FinishedFlag, now: Instant) -> bool {
        if !matches!(self.frame, Frame::Finishing { .. }) { return false; }
        if !finished.on(gpu) {
            self.lost();
            return false;
        }
        self.step(FirstFrameEvent::Checked { finished: finished.finished(), now });
        self.ready()
    }
    /// The presented frame won't finish on the device the window draws with: a later one draws
    /// it.
    pub(in crate::window) fn lost(&mut self) { self.step(FirstFrameEvent::Lost); }
    /// The first frame was reported.
    pub(in crate::window) fn notify(&mut self) { self.step(FirstFrameEvent::Notified); }
    /// Hidden frames settle, except the refresh a reveal waits on: its new motion runs on.
    pub(in crate::window) fn settles(&self) -> bool { !(self.revealing() && self.notified()) }
    /// A finished frame still owes the first readiness, or a refresh owes its reveal.
    pub(in crate::window) fn pending(&self) -> bool { self.ready() && (!self.notified() || self.revealing()) }
    pub(in crate::window) fn complete(&mut self) -> bool { Self::shows(self.step(FirstFrameEvent::Complete)) }

    /// The GPU is working on a presented frame the window waits on.
    #[cfg(test)]
    pub(in crate::window) fn finishing(&self) -> bool { matches!(self.frame, Frame::Finishing { .. }) }

    /// A launcher whose first frame has completed and been reported.
    #[cfg(test)]
    pub(in crate::window) fn drawn_notified() -> Self {
        FirstFrame { frame: Frame::Drawn { preparing: None }, notice: Notice::Sent, ..FirstFrame::default() }
    }
}

/// Whether the GPU finished the frame `attempt` names, on the device it was presented on. Each
/// attempt has its own flag, so the GPU finishing an earlier frame, or one on a device since
/// replaced, says nothing about it.
#[derive(Default)]
pub(in crate::window) struct FinishedFlag {
    attempt: Option<Attempt>,
    gpu: Weak<Gpu>,
    done: Arc<AtomicBool>,
}

impl FinishedFlag {
    /// A flag the GPU sets once it finishes the work submitted so far, from whichever thread
    /// polls the device, then calls `wake`.
    fn arm(gpu: &Arc<Gpu>, attempt: Attempt, wake: impl FnOnce() + Send + 'static) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let set = done.clone();
        gpu.queue.on_submitted_work_done(move || {
            set.store(true, Ordering::Release);
            wake();
        });
        FinishedFlag { attempt: Some(attempt), gpu: Arc::downgrade(gpu), done }
    }

    fn on(&self, gpu: &Arc<Gpu>) -> bool { std::ptr::eq(self.gpu.as_ptr(), Arc::as_ptr(gpu)) }

    fn finished(&self) -> Option<Attempt> { self.attempt.filter(|_| self.done.load(Ordering::Acquire)) }
}

#[cfg(test)]
#[path = "first_frame_tests.rs"]
mod tests;
