use std::time::Duration;

const SAME_INSTANT: f64 = 1e-6;
const STACKED_POLLS: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wake {
    After(Duration),
    At(f64),
}

impl Wake {
    pub(crate) fn deadline(self, from: f64) -> f64 {
        match self {
            Wake::After(delay) => from + delay.as_secs_f64(),
            Wake::At(due) => due,
        }
    }

    pub(crate) fn due_by(self, from: f64, clock: f64) -> bool {
        self.deadline(from) <= clock
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn left(self, from: f64) -> Duration {
        match self {
            Wake::After(delay) => delay,
            Wake::At(due) => Duration::try_from_secs_f64((due - from).max(0.0)).unwrap_or(Duration::MAX),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Deadlines {
    app: Vec<f64>,
    timers: Vec<f64>,
    poll_after: Vec<(Duration, f64)>,
    stacked_polls: u32,
    #[cfg(debug_assertions)]
    asked: Vec<f64>,
    #[cfg(debug_assertions)]
    asked_spent: bool,
    #[cfg(debug_assertions)]
    poll_at: Vec<f64>,
    #[cfg(debug_assertions)]
    moved_polls: u32,
}

impl Deadlines {
    pub(crate) fn insert_app(&mut self, deadline: f64) {
        if insert(&mut self.app, deadline) { self.note_asked(deadline); }
    }

    pub(crate) fn poll_asked(&mut self, clock: f64, wakes: &[Wake]) {
        let asked = wakes.iter().filter_map(|wake| match wake {
            Wake::After(delay) if !delay.is_zero() => Some(*delay),
            _ => None,
        });
        let stacks = asked.clone().any(|delay| {
            self.poll_after.iter().any(|&(earlier, due)| earlier == delay && due > clock && (clock + delay.as_secs_f64() - due).abs() > SAME_INSTANT)
        });
        self.stacked_polls = if stacks { self.stacked_polls.saturating_add(1) } else { 0 };
        self.poll_after.clear();
        self.poll_after.extend(asked.map(|delay| (delay, clock + delay.as_secs_f64())));
        if self.polls_stacking() {
            crate::tooling::perf_warn::poll_wakes_pile_up();
        }
        #[cfg(debug_assertions)]
        self.poll_asked_at(clock, wakes);
    }

    #[cfg(debug_assertions)]
    fn poll_asked_at(&mut self, clock: f64, wakes: &[Wake]) {
        let near = |list: &[f64], due: f64| list.iter().any(|t| (t - due).abs() <= SAME_INSTANT);
        let dues: Vec<f64> = wakes.iter().filter_map(|wake| match *wake {
            Wake::At(due) if due > clock => Some(due),
            _ => None,
        }).collect();
        let moved = dues.iter().any(|&due| !near(&self.poll_at, due))
            && self.poll_at.iter().any(|&left| left > clock && !near(&dues, left));
        self.moved_polls = if moved { self.moved_polls + 1 } else { 0 };
        self.poll_at = dues;
        if self.moved_polls == STACKED_POLLS {
            crate::tooling::perf_warn::poll_wake_at_moves();
        }
    }

    pub(crate) fn polls_stacking(&self) -> bool {
        self.stacked_polls >= STACKED_POLLS
    }

    pub(crate) fn insert_timer(&mut self, deadline: f64) {
        if insert(&mut self.timers, deadline) { self.note_asked(deadline); }
    }

    #[inline(always)]
    #[cfg_attr(not(debug_assertions), allow(unused_variables))]
    fn note_asked(&mut self, deadline: f64) {
        #[cfg(debug_assertions)]
        self.asked.push(deadline);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn take_chained(&mut self, clock: f64) -> bool {
        let chained = std::mem::take(&mut self.asked_spent) || self.asked.iter().any(|t| *t <= clock);
        self.asked.clear();
        chained
    }

    pub(crate) fn first(&self) -> Option<f64> {
        match (self.app.first(), self.timers.first()) {
            (Some(a), Some(t)) => Some(a.min(*t)),
            (a, t) => a.or(t).copied(),
        }
    }

    pub(crate) fn any_due(&self, clock: f64) -> bool {
        self.first().is_some_and(|t| t <= clock)
    }

    pub(crate) fn drain_due(&mut self, clock: f64) {
        #[cfg(debug_assertions)]
        {
            self.asked_spent |= self.asked.iter().any(|t| *t <= clock);
            self.asked.retain(|t| *t > clock);
        }
        for list in [&mut self.app, &mut self.timers] {
            let due = list.partition_point(|t| *t <= clock);
            list.drain(..due);
        }
    }

    #[cfg(test)]
    pub(crate) fn all(&self) -> Vec<f64> {
        let mut all = [self.app.as_slice(), self.timers.as_slice()].concat();
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() <= SAME_INSTANT);
        all
    }

    #[cfg(test)]
    pub(crate) fn app_len(&self) -> usize {
        self.app.len()
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.app.clear();
        self.timers.clear();
        #[cfg(debug_assertions)]
        {
            self.asked.clear();
            self.asked_spent = false;
        }
    }
}

fn insert(list: &mut Vec<f64>, deadline: f64) -> bool {
    let index = list.partition_point(|t| *t < deadline);
    let near = |i: usize| list.get(i).is_some_and(|t| (t - deadline).abs() <= SAME_INSTANT);
    if near(index) || index.checked_sub(1).is_some_and(near) {
        return false;
    }
    list.insert(index, deadline);
    true
}
