use super::*;

#[derive(Default)]
pub(in crate::runtime) struct LoopPace {
    period: Option<f64>,
    steered_until: f64,
    answering: Option<f64>,
}

impl tracks::MotionState {
    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    pub(in crate::runtime) fn set_ambient_period(&mut self, period: Option<std::time::Duration>) {
        self.loop_pace.period = period.map(|p| p.as_secs_f64()).filter(|p| *p > 0.0);
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    pub(in crate::runtime) fn note_steering_input(&mut self, clock: f64) {
        self.loop_pace.steered_until = clock + crate::frame::clock::STEERED_IDLE.as_secs_f64();
    }

    pub(in crate::runtime) fn paced(&self, dt: f64, clock: f64) -> f64 {
        match self.loop_pace.period {
            Some(period) if clock > self.loop_pace.steered_until => dt.max(period),
            _ => dt,
        }
    }

    pub(in crate::runtime) fn answer_loop_wake(&mut self, due: Option<f64>) {
        self.loop_pace.answering = due;
    }

    pub(in crate::runtime) fn next_loop_wake(&self, dt: f64, clock: f64) -> f64 {
        next_step(self.loop_pace.answering, self.paced(dt, clock), clock)
    }
}

pub(in crate::runtime) fn next_step(due: Option<f64>, dt: f64, clock: f64) -> f64 {
    match due {
        Some(due) if due <= clock && clock - due <= dt / 2.0 => due + dt,
        _ => clock + dt,
    }
}
