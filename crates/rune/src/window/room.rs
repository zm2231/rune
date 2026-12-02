//! When a Windows swap chain can take a surface's next frame (`win32::slot`), as a state machine
//! over its frame-latency waitable object with no Windows calls, so every platform's tests run it.
//!
//! The swap chain holds at most one frame the compositor hasn't taken, and signals its object when
//! the compositor takes it. A frame that finds the swap chain full waits for the signal, giving up
//! after a while because a swap chain that was made again or lost never signals. It gives up only
//! once the GPU has finished the frame before it: on a busy device (another window's work queued
//! ahead, a software adapter) the signal is late because the GPU is, and a frame added each time
//! the wait gave up would queue more work than the GPU gets through, so every later frame, this
//! window's and the others' on the device, would reach the screen later still.
//!
//! A signal names no frame, but each present is signalled once: a frame drawn after its wait gave
//! up (late) is signalled later, after the next frame was presented, so the signals that come
//! next are counted against late frames first. The compositor never takes a frame the GPU hasn't
//! finished, so a signal while the owed frame is unfinished is an earlier frame's too.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::time::Instant;

/// Upper bound on extra polls that drain surplus counts, in case the object is not a semaphore
/// (such as a manual-reset event in tests).
pub(crate) const MAX_DRAIN: usize = 64;

/// A swap chain's frame-latency object.
pub(crate) trait Waitable {
    type Wait: Waited;
    /// Whether it is signalled, taking one count when it is.
    fn poll(&self) -> bool;
    /// A wait that wakes the loop once it is signalled or the wait gives up; none when no wait
    /// could be made.
    fn wait(&self) -> Option<Self::Wait>;
}

/// A wait that came back.
pub(crate) trait Waited {
    /// It gave up rather than seeing the object signalled.
    fn timed_out(&self) -> bool;
}

/// Whether the GPU has finished a presented frame: set from `Queue::on_submitted_work_done`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Drawn(Arc<AtomicBool>);

impl Drawn {
    pub(crate) fn finish(&self) { self.0.store(true, Ordering::Release); }

    pub(crate) fn done(&self) -> bool { self.0.load(Ordering::Acquire) }
}

/// One surface's swap chain, as its next frame sees it.
#[derive(Debug)]
pub(crate) struct Room<W> {
    queue: Queue<W>,
    /// Frames drawn after their wait gave up whose signal hasn't come: the next signals are
    /// theirs, oldest first, before one can be the owed frame's.
    late: u32,
    size: Size,
}

impl<W> Default for Room<W> {
    fn default() -> Self { Room { queue: Queue::Free, late: 0, size: Size::Current } }
}

pub(crate) const RESIZE_CHECK: std::time::Duration = std::time::Duration::from_millis(16);

#[derive(Clone, Debug, Default)]
enum Size {
    #[default]
    Current,
    Owed { queued: Drawn, check: Instant },
}

#[derive(Clone, Debug)]
pub(crate) enum Resize {
    Now,
    Waits,
    Marks(Drawn),
}

#[derive(Debug, Default)]
enum Queue<W> {
    /// No frame of ours is owed (none yet, or the swap chain was made again).
    #[default]
    Free,
    /// A frame was presented, and the GPU says through `Drawn` when it finished it. The next one
    /// waits until the object says the compositor took it.
    Owed(Drawn),
    /// Owed, with the wait for the object registered.
    Waiting(W, Drawn),
}

/// What the surface's next frame does (`Room::take`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Take {
    /// Draw now.
    Draw,
    /// Draw now: the compositor took the frame before it.
    Taken,
    /// Don't: the registered wait wakes the loop for it.
    Later,
}

/// What a wait that came back found (`Room::came_back`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Back {
    /// The compositor took the frame: the next one may draw.
    Taken,
    /// The wait gave up on a frame the GPU finished, as on a swap chain that won't signal: the
    /// next one draws anyway.
    GaveUp,
    /// The wait gave up while the GPU still works on the frame: the next one waits again.
    Again,
    /// No wait was registered.
    Stale,
}

impl<W: Waited> Room<W> {
    /// Whether a wait for the object is registered.
    pub(crate) fn waiting(&self) -> bool { matches!(self.queue, Queue::Waiting(..)) }

    /// The frame about to draw takes the swap chain's room, or waits for it. `object` is the swap
    /// chain's, none once it has none. A free swap chain first drains counts no frame of ours is
    /// owed (its first, a late frame's), which would let the next frame through before the
    /// compositor took this one. A wait stays registered across an in-place `ResizeBuffers`,
    /// whose kernel semaphore and count survive. `poll_gpu` drives the device's callbacks without
    /// waiting, so `Drawn` is current when a signal is weighed.
    pub(crate) fn take<O: Waitable<Wait = W>>(&mut self, object: Option<&O>, poll_gpu: impl FnOnce()) -> Take {
        let Some(object) = object else {
            self.reset();
            return Take::Draw;
        };
        match std::mem::take(&mut self.queue) {
            Queue::Free => {
                self.drain(object);
                Take::Draw
            }
            Queue::Waiting(wait, drawn) => {
                self.queue = Queue::Waiting(wait, drawn);
                Take::Later
            }
            Queue::Owed(drawn) => {
                if self.owed_signalled(object, &drawn, poll_gpu) {
                    self.drain(object);
                    return Take::Taken;
                }
                match object.wait() {
                    Some(wait) => {
                        self.queue = Queue::Waiting(wait, drawn);
                        Take::Later
                    }
                    None => Take::Draw,
                }
            }
        }
    }

    /// The registered wait came back. The caller polls the device first, so `Drawn` is current.
    /// A signal the wait took that belongs to a late frame, or that came while the owed frame is
    /// unfinished, leaves it owed.
    pub(crate) fn came_back(&mut self) -> Back {
        match std::mem::take(&mut self.queue) {
            Queue::Waiting(wait, drawn) if wait.timed_out() && !drawn.done() => {
                self.queue = Queue::Owed(drawn);
                Back::Again
            }
            Queue::Waiting(wait, _) if wait.timed_out() => {
                self.late += 1;
                Back::GaveUp
            }
            Queue::Waiting(_, drawn) if self.late > 0 || !drawn.done() => {
                self.late = self.late.saturating_sub(1);
                self.queue = Queue::Owed(drawn);
                Back::Again
            }
            Queue::Waiting(..) => Back::Taken,
            other => {
                self.queue = other;
                Back::Stale
            }
        }
    }

    /// Whether the compositor has taken the owed frame, asked without registering a wait; the
    /// next frame then draws at once. `poll_gpu` as for `take`.
    pub(crate) fn poll_taken<O: Waitable<Wait = W>>(&mut self, object: Option<&O>, poll_gpu: impl FnOnce()) -> bool {
        let (Queue::Owed(drawn), Some(object)) = (&self.queue, object) else { return false };
        let drawn = drawn.clone();
        if !self.owed_signalled(object, &drawn, poll_gpu) { return false; }
        self.drain(object);
        self.queue = Queue::Free;
        true
    }

    pub(crate) fn resize(&mut self, now: Instant, idle: bool) -> Resize {
        if idle {
            self.size = Size::Current;
            return Resize::Now;
        }
        if let Size::Owed { check, .. } = &mut self.size {
            *check = now + RESIZE_CHECK;
            return Resize::Waits;
        }
        let queued = Drawn::default();
        self.size = Size::Owed { queued: queued.clone(), check: now + RESIZE_CHECK };
        Resize::Marks(queued)
    }

    pub(crate) fn resize_owed(&self) -> bool { matches!(self.size, Size::Owed { .. }) }

    pub(crate) fn resize_deadline(&self) -> Option<Instant> {
        match &self.size {
            Size::Owed { check, .. } => Some(*check),
            Size::Current => None,
        }
    }

    pub(crate) fn resize_ready(&mut self, now: Instant) -> bool {
        match &mut self.size {
            Size::Owed { queued, .. } if queued.done() => {
                self.size = Size::Current;
                true
            }
            Size::Owed { check, .. } => {
                *check = now + RESIZE_CHECK;
                false
            }
            Size::Current => false,
        }
    }

    /// A frame was presented: the caller finishes the returned `Drawn` when the GPU has.
    #[must_use]
    pub(crate) fn presented(&mut self) -> Drawn {
        let drawn = Drawn::default();
        self.queue = Queue::Owed(drawn.clone());
        drawn
    }

    /// The swap chain was configured in place (`ResizeBuffers`): on success it is the same swap
    /// chain and keeps its object and count, so an owed frame stays owed, but presents it
    /// discarded may never signal, so no late signal is expected; on failure the swap chain is
    /// gone.
    pub(crate) fn reconfigured(&mut self, ok: bool) {
        self.size = Size::Current;
        if ok { self.late = 0; } else { self.reset(); }
    }

    /// The swap chain was replaced or dropped: nothing of ours is queued on it.
    pub(crate) fn reset(&mut self) { *self = Room::default(); }

    /// Takes the object's counts until one is the owed frame's: late frames' signals come first,
    /// and one while the owed frame is unfinished is an earlier frame's.
    fn owed_signalled<O: Waitable>(&mut self, object: &O, drawn: &Drawn, poll_gpu: impl FnOnce()) -> bool {
        let mut poll_gpu = Some(poll_gpu);
        for _ in 0..MAX_DRAIN {
            if !object.poll() { return false; }
            if self.late > 0 {
                self.late -= 1;
                continue;
            }
            if !drawn.done() && let Some(poll) = poll_gpu.take() { poll(); }
            if drawn.done() { return true; }
        }
        false
    }

    /// Counts no owed frame waits on: late frames' signals, or a new swap chain's own.
    fn drain<O: Waitable>(&mut self, object: &O) {
        for _ in 0..MAX_DRAIN {
            if !object.poll() { break; }
            self.late = self.late.saturating_sub(1);
        }
    }
}

#[cfg(test)]
#[path = "room_tests.rs"]
mod tests;
