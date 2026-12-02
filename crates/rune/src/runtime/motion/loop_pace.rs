use super::*;

#[derive(Default)]
pub(in crate::runtime) struct LoopPace {
    period: Option<f64>,
    steered_until: f64,
    answering: Option<(f64, f64)>,
    step: Option<f64>,
}

impl tracks::MotionState {
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::runtime) fn set_ambient_period(&mut self, period: Option<std::time::Duration>) {
        self.loop_pace.period = period.map(|p| p.as_secs_f64()).filter(|p| *p > 0.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::runtime) fn note_steering_input(&mut self, clock: f64) {
        self.loop_pace.steered_until = clock + crate::frame::clock::STEERED_IDLE.as_secs_f64();
    }

    pub(in crate::runtime) fn paced(&self, dt: f64, clock: f64) -> f64 {
        match self.loop_pace.period {
            Some(period) if clock > self.loop_pace.steered_until => dt.max(period),
            _ => dt,
        }
    }

    /// The stepped loops' shortest period, as paint read it (`Runtime::ambient` in full).
    pub(in crate::runtime) fn set_loop_step(&mut self, step: Option<f64>) {
        self.loop_pace.step = step;
    }

    pub(in crate::runtime) fn loop_step_period(&self) -> Option<f64> {
        self.loop_pace.step
    }

    pub(in crate::runtime) fn answer_loop_wake(&mut self, wake: Option<(f64, f64)>) {
        self.loop_pace.answering = wake;
    }

    pub(in crate::runtime) fn next_loop_wake(&self, dt: f64, clock: f64, t: f64, time_scale: f64) -> (f64, f64) {
        next_step(self.loop_pace.answering, self.paced(dt, clock), clock, t, time_scale)
    }
}

/// A stepped loop's next wake and its animation time, `dt` after the step at `clock` (animation
/// time `t`). A step that answers its wake (`answered`: deadline and animation time) within half
/// a period keeps the loop's grid, so wake latency doesn't stretch the period; a later one starts
/// the next period from itself.
pub(in crate::runtime) fn next_step(answered: Option<(f64, f64)>, dt: f64, clock: f64, t: f64, time_scale: f64) -> (f64, f64) {
    match answered {
        Some((due, phase)) if due <= clock && clock - due <= dt / 2.0 => (due + dt, phase + dt * time_scale),
        _ => (clock + dt, t + dt * time_scale),
    }
}
