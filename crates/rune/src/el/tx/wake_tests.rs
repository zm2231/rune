//! A handler's wake deadline: unrepresentable times never panic, and never keep the window awake.

use super::*;
use crate::runtime::Wake;

#[test]
fn an_infinite_or_unrepresentable_deadline_never_panics() {
    let mut tx = Tx::default();
    tx.wake_at(f64::INFINITY);
    tx.wake_at(f64::NAN);
    tx.wake_at(f64::NEG_INFINITY);
    assert!(tx.wakes.is_empty(), "an infinite or NaN deadline can never fire");

    // A finite deadline past Duration's range waits a year instead of panicking.
    tx.wake_at(f64::MAX);
    assert_eq!(tx.wakes, [Wake::At(31_536_000.0)]);

    // A reachable deadline keeps the time it asks for, past or not.
    tx.wake_at(2.5);
    assert_eq!(tx.wakes[1], Wake::At(2.5));
    tx.wake_at(-5.0);
    assert_eq!(tx.wakes[2], Wake::At(-5.0), "a deadline already past wakes the next frame");
}
