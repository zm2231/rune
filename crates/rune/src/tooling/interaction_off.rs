use crate::frame::profile::Phase;

#[inline(always)]
pub(crate) fn active() -> bool { false }

pub(crate) fn add(_: Phase, _: f64) {}

pub(crate) mod gate {
    pub(crate) fn headless() {}
}
