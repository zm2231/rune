use super::*;

impl RuntimeCore {
    pub(super) fn timed_action(&mut self, action: Action, run: impl FnOnce(&mut Self, Action) -> ActionResult) -> ActionResult { run(self, action) }

    pub(super) fn interaction_frame_begins(&mut self) {}

    pub(super) fn interaction_reused(&mut self, _: &[super::memo_reuse::ReusedSpan]) {}

    pub(super) fn interaction_built(&mut self) {}

    pub(crate) fn interaction_presented(&mut self, _: crate::time::Instant, _: Option<crate::time::Instant>) {}

    pub(crate) fn interaction_flush(&mut self) {}
}
