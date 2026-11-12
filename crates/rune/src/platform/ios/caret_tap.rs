//! A tap on the focused text field that leaves its caret where it was shows the field's menu, as
//! in any iOS text field: an empty field offers Paste. Compiled on every target so the tap's
//! states are tested off-device.

use crate::edit::ImeText;
use crate::machine::Effects;

/// How far a finger may move, in points, and still be a tap.
pub(crate) const TAP_SLOP: f32 = 10.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum State {
    #[default]
    Idle,
    /// Finger `id` came down at `at` on the focused field, whose text and caret were `before`.
    Down { id: u64, at: (f32, f32), before: ImeText },
    /// That finger lifted without moving: the frame that applies the tap tells whether the caret
    /// moved.
    Lifted { before: ImeText },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    /// The first finger down. `field` is the focused field's text when the finger is on it and
    /// its caret is collapsed.
    Down { id: u64, at: (f32, f32), field: Option<ImeText> },
    Moved { id: u64, at: (f32, f32) },
    Up { id: u64 },
    Cancelled,
    /// A frame ran: the focused field's text now, and whether a menu is open or waiting.
    Frame { now: Option<ImeText>, menu: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Effect {
    /// Show the focused field's menu.
    OpenMenu,
}

pub(crate) fn step(state: &mut State, event: Event) -> Effects<Effect> {
    match (std::mem::take(state), event) {
        (_, Event::Down { id, at, field: Some(before) }) => {
            *state = State::Down { id, at, before };
            Effects::none()
        }
        (State::Down { id, at, before }, Event::Moved { id: moved, at: to }) => {
            if moved != id || (to.0 - at.0).hypot(to.1 - at.1) <= TAP_SLOP {
                *state = State::Down { id, at, before };
            }
            Effects::none()
        }
        (State::Down { id, before, .. }, Event::Up { id: lifted }) if lifted == id => {
            *state = State::Lifted { before };
            Effects::none()
        }
        (State::Down { id, at, before }, Event::Up { .. } | Event::Frame { .. }) => {
            *state = State::Down { id, at, before };
            Effects::none()
        }
        (State::Lifted { before }, Event::Frame { now, menu }) => {
            if now.as_ref() == Some(&before) && !menu { Effects::one(Effect::OpenMenu) } else { Effects::none() }
        }
        (State::Lifted { before }, Event::Moved { .. } | Event::Up { .. }) => {
            *state = State::Lifted { before };
            Effects::none()
        }
        (_, Event::Down { field: None, .. } | Event::Cancelled) | (State::Idle, _) => Effects::none(),
    }
}

#[cfg(test)]
#[path = "caret_tap_tests.rs"]
mod tests;
