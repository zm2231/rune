use super::*;

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    step(state, event).into_iter().collect()
}

fn busy(notice: Notice) -> Event {
    Event::Arrived { notice, busy: true }
}

#[test]
fn a_memory_warning_posted_during_a_turn_waits_for_the_turn_to_end() {
    let mut state = State::default();
    assert!(run(&mut state, busy(Notice::MemoryWarning)).is_empty());
    assert_eq!(run(&mut state, Event::TurnEnded), [Effect::Handle(Notice::MemoryWarning)]);
    assert!(run(&mut state, Event::TurnEnded).is_empty());
}

#[test]
fn a_notice_outside_a_turn_is_handled_at_once() {
    let mut state = State::default();
    assert_eq!(run(&mut state, Event::Arrived { notice: Notice::TextSize, busy: false }), [Effect::Handle(Notice::TextSize)]);
}

#[test]
fn held_notices_keep_their_order_and_a_repeat_in_a_row_counts_once() {
    let mut state = State::default();
    for notice in [Notice::MemoryWarning, Notice::MemoryWarning, Notice::Background, Notice::Foreground, Notice::Background] {
        assert!(run(&mut state, busy(notice)).is_empty());
    }
    assert_eq!(
        run(&mut state, Event::TurnEnded),
        [Notice::MemoryWarning, Notice::Background, Notice::Foreground, Notice::Background].map(Effect::Handle),
    );
}

#[test]
fn a_notice_that_finds_others_held_is_handled_after_them() {
    let mut state = State::default();
    run(&mut state, busy(Notice::Inactive));
    assert_eq!(
        run(&mut state, Event::Arrived { notice: Notice::Active, busy: false }),
        [Effect::Handle(Notice::Inactive), Effect::Handle(Notice::Active)],
    );
}

#[test]
fn keyboard_moves_held_during_a_turn_all_land_in_order() {
    let mut state = State::default();
    let up = Notice::Keyboard { overlap: 300.0, height: 800.0 };
    let down = Notice::Keyboard { overlap: 0.0, height: 800.0 };
    run(&mut state, busy(up));
    run(&mut state, busy(down));
    assert_eq!(run(&mut state, Event::TurnEnded), [Effect::Handle(up), Effect::Handle(down)]);
}
