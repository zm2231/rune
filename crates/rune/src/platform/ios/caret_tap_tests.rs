use crate::edit::ImeText;

use super::{Effect, Event, State, step};

fn field(text: &str, caret: usize) -> ImeText {
    ImeText { text: text.to_owned(), start: 0, selection: caret..caret }
}

fn run(state: &mut State, events: impl IntoIterator<Item = Event>) -> Vec<Effect> {
    events.into_iter().flat_map(|e| step(state, e)).collect()
}

#[test]
fn a_tap_that_leaves_the_caret_where_it_was_shows_the_fields_menu_once() {
    let mut state = State::default();
    let before = field("", 0);
    let effects = run(&mut state, [
        Event::Down { id: 1, at: (40.0, 20.0), field: Some(before.clone()) },
        Event::Frame { now: Some(before.clone()), menu: false },
        Event::Moved { id: 1, at: (44.0, 23.0) },
        Event::Up { id: 1 },
        Event::Frame { now: Some(before.clone()), menu: false },
        Event::Frame { now: Some(before), menu: false },
    ]);
    assert_eq!(effects, [Effect::OpenMenu]);
    assert_eq!(state, State::Idle);
}

#[test]
fn a_tap_that_moves_the_caret_a_drag_a_second_finger_or_an_open_menu_shows_nothing() {
    let before = field("hello", 5);
    let tap = |after: ImeText, menu: bool| {
        let mut state = State::default();
        run(&mut state, [
            Event::Down { id: 1, at: (40.0, 20.0), field: Some(before.clone()) },
            Event::Up { id: 1 },
            Event::Frame { now: Some(after), menu },
        ])
    };
    assert!(tap(field("hello", 2), false).is_empty(), "the tap placed the caret");
    assert!(tap(before.clone(), true).is_empty(), "a menu is already up");

    let mut state = State::default();
    assert!(run(&mut state, [
        Event::Down { id: 1, at: (40.0, 20.0), field: Some(before.clone()) },
        Event::Moved { id: 1, at: (40.0, 40.0) },
        Event::Up { id: 1 },
        Event::Frame { now: Some(before.clone()), menu: false },
    ]).is_empty(), "a drag past the slop scrolls");

    let mut state = State::default();
    assert!(run(&mut state, [
        Event::Down { id: 1, at: (40.0, 20.0), field: Some(before.clone()) },
        Event::Down { id: 2, at: (90.0, 20.0), field: None },
        Event::Up { id: 1 },
        Event::Frame { now: Some(before.clone()), menu: false },
    ]).is_empty(), "a second finger makes a pinch, not a tap");

    let mut state = State::default();
    assert!(run(&mut state, [
        Event::Down { id: 1, at: (40.0, 20.0), field: Some(before.clone()) },
        Event::Cancelled,
        Event::Up { id: 1 },
        Event::Frame { now: Some(before), menu: false },
    ]).is_empty(), "a touch UIKit cancelled is no tap");
}
