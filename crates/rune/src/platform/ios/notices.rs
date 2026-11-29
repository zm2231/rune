use crate::machine::Effects;

#[derive(Debug, PartialEq)]
pub(crate) struct State<N> {
    held: Vec<N>,
}

impl<N> Default for State<N> {
    fn default() -> Self {
        Self { held: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event<N> {
    Arrived { notice: N, busy: bool },
    TurnEnded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Effect<N> {
    Handle(N),
}

pub(crate) fn step<N: PartialEq>(state: &mut State<N>, event: Event<N>) -> Effects<Effect<N>> {
    match event {
        Event::Arrived { notice, busy: true } => {
            if state.held.last() != Some(&notice) { state.held.push(notice); }
            Effects::none()
        }
        Event::Arrived { notice, busy: false } => {
            let mut effects = drain(state);
            effects.push(Effect::Handle(notice));
            effects
        }
        Event::TurnEnded => drain(state),
    }
}

fn drain<N>(state: &mut State<N>) -> Effects<Effect<N>> {
    let mut effects = Effects::none();
    effects.extend(state.held.drain(..).map(Effect::Handle));
    effects
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
