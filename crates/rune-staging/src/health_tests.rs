use std::cell::Cell;

use super::{PollFailed, wait_until};

#[test]
fn a_wait_ends_once_its_work_is_done() {
    let polls = Cell::new(0);
    let waited = wait_until(|| {
        polls.set(polls.get() + 1);
        Ok(polls.get() == 3)
    }, || true);
    assert!(waited.is_ok());
    assert_eq!(polls.get(), 3);
}

#[test]
fn a_wait_on_a_lost_device_ends_with_the_loss() {
    let waited = wait_until(|| Err(PollFailed::Lost), || panic!("a lost device is not waited for"));
    assert!(matches!(waited, Err(PollFailed::Lost)));
}

#[test]
fn a_wait_that_runs_out_of_time_ends_as_a_timeout() {
    let waited = wait_until(|| Ok(false), || false);
    assert!(matches!(waited, Err(PollFailed::Wait(wgpu::PollError::Timeout))));
}
