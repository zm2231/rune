use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{INITIAL_RETRY, MAX_RETRY, Retire, RetireEffect, RetireEvent};

#[test]
fn retire_state_machine_backs_off_and_clears_on_external_completion() {
    let start = crate::time::now();
    let mut retire: Retire<()> = Retire::default();
    assert_eq!(retire.deadline(), None);

    let done = Arc::new(AtomicBool::new(false));
    assert!(retire.step(RetireEvent::Busy { gpu: (), done: done.clone(), now: start }).is_empty());
    let mut due = start + INITIAL_RETRY;
    assert_eq!(retire.deadline(), Some(due));

    // Before due, nothing polls.
    assert!(retire.step(RetireEvent::Due { now: start + Duration::from_millis(8) }).is_empty());

    // At each due time while still busy, polls once and doubles the delay up to MAX_RETRY.
    let mut expected_delay = INITIAL_RETRY;
    for _ in 0..6 {
        let effects: Vec<_> = retire.step(RetireEvent::Due { now: due }).into_iter().collect();
        assert_eq!(effects, vec![RetireEffect::PollNow]);
        assert!(retire.step(RetireEvent::StillBusy { now: due }).is_empty());
        expected_delay = (expected_delay * 2).min(MAX_RETRY);
        due += expected_delay;
        assert_eq!(retire.deadline(), Some(due));
    }
    assert_eq!(expected_delay, MAX_RETRY);

    // Another surface's submit retiring the submission flips `done`: deadline clears immediately
    // and the next Due skips polling.
    done.store(true, Ordering::Release);
    assert_eq!(retire.deadline(), None);
    assert!(retire.step(RetireEvent::Due { now: due }).is_empty());
    assert!(matches!(retire, Retire::Idle));
}

#[test]
fn retire_state_machine_clears_on_finished() {
    let start = crate::time::now();
    let mut retire: Retire<()> = Retire::default();
    let done = Arc::new(AtomicBool::new(false));
    retire.step(RetireEvent::Busy { gpu: (), done, now: start });
    assert!(retire.deadline().is_some());
    retire.clear();
    assert_eq!(retire.deadline(), None);
    assert!(matches!(retire, Retire::Idle));
}
