use crate::machine::Effects;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Notice {
    MemoryWarning,
    Foreground,
    Background,
    Active,
    Inactive,
    Terminate,
    TextSize,
    DisplayOptions,
    ReduceMotion,
    PointerLock,
    Keyboard { overlap: f64, height: f64 },
    Layout,
    Window,
    Traits,
    Tint,
    SafeArea,
    Accessibility,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct State {
    held: Vec<Notice>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    Arrived { notice: Notice, busy: bool },
    TurnEnded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Effect {
    Handle(Notice),
}

pub(crate) fn step(state: &mut State, event: Event) -> Effects<Effect> {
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

fn drain(state: &mut State) -> Effects<Effect> {
    let mut effects = Effects::none();
    effects.extend(state.held.drain(..).map(Effect::Handle));
    effects
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
