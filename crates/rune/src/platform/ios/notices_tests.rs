use super::*;

type Notice = &'static str;

fn run(state: &mut State<Notice>, event: Event<Notice>) -> Vec<Effect<Notice>> {
    step(state, event).into_iter().collect()
}

fn busy(notice: Notice) -> Event<Notice> {
    Event::Arrived { notice, busy: true }
}

#[test]
fn a_memory_warning_posted_during_a_turn_waits_for_the_turn_to_end() {
    let mut state = State::default();
    assert!(run(&mut state, busy("memory warning")).is_empty());
    assert_eq!(run(&mut state, Event::TurnEnded), [Effect::Handle("memory warning")]);
    assert!(run(&mut state, Event::TurnEnded).is_empty());
}

#[test]
fn a_notice_outside_a_turn_is_handled_at_once() {
    let mut state = State::default();
    assert_eq!(run(&mut state, Event::Arrived { notice: "text size", busy: false }), [Effect::Handle("text size")]);
}

#[test]
fn held_notices_keep_their_order_and_a_repeat_in_a_row_counts_once() {
    let mut state = State::default();
    for notice in ["memory warning", "memory warning", "background", "foreground", "background"] {
        assert!(run(&mut state, busy(notice)).is_empty());
    }
    assert_eq!(
        run(&mut state, Event::TurnEnded),
        ["memory warning", "background", "foreground", "background"].map(Effect::Handle),
    );
}

#[test]
fn a_notice_that_finds_others_held_is_handled_after_them() {
    let mut state = State::default();
    run(&mut state, busy("inactive"));
    assert_eq!(
        run(&mut state, Event::Arrived { notice: "active", busy: false }),
        [Effect::Handle("inactive"), Effect::Handle("active")],
    );
}

#[test]
fn keyboard_moves_held_during_a_turn_all_land_in_order() {
    let mut state = State::default();
    let up = "keyboard up";
    let down = "keyboard down";
    run(&mut state, busy(up));
    run(&mut state, busy(down));
    assert_eq!(run(&mut state, Event::TurnEnded), [Effect::Handle(up), Effect::Handle(down)]);
}
