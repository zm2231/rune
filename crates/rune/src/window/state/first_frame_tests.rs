use std::time::Duration;

use super::{FIRST_CHECK, FirstFrame, FirstFrameEffect, FirstFrameEvent, MAX_CHECK};
use crate::machine::Attempt;

fn present(frame: &mut FirstFrame, now: crate::time::Instant) -> Option<Attempt> {
    frame.step(FirstFrameEvent::Presented { now }).into_iter().find_map(|effect| match effect {
        FirstFrameEffect::Ask { attempt } => Some(attempt),
        _ => None,
    })
}

#[test]
fn a_presented_first_frame_is_ready_only_once_the_gpu_finishes_it() {
    let now = crate::time::now();
    let mut frame = FirstFrame::opened(now);
    let attempt = present(&mut frame, now).expect("the first present asks the GPU");
    assert!(frame.finishing() && !frame.ready() && !frame.pending(), "presenting isn't finishing");
    assert_eq!(frame.check_at(), Some(now + FIRST_CHECK));

    let mut at = now;
    let mut waits = Vec::new();
    for _ in 0..6 {
        at = frame.check_at().expect("still asking");
        frame.step(FirstFrameEvent::Checked { finished: None, now: at });
        waits.push(frame.check_at().unwrap() - at);
    }
    assert_eq!(waits, [8, 16, 32, 64, 64, 64].map(Duration::from_millis), "asks less often while the GPU stays busy, up to MAX_CHECK");
    assert_eq!(*waits.last().unwrap(), MAX_CHECK);
    assert!(!frame.ready() && !frame.notified());

    assert_eq!(present(&mut frame, at), None, "frames presented meanwhile don't move the attempt");
    frame.step(FirstFrameEvent::Checked { finished: Some(attempt), now: at });
    assert!(frame.ready() && frame.pending() && frame.check_at().is_none(), "the finished frame owes its readiness");
    assert_eq!(present(&mut frame, at), None, "a ready window asks nothing more");
}

#[test]
fn an_answer_for_a_frame_the_window_gave_up_on_finishes_nothing() {
    let now = crate::time::now();
    let mut frame = FirstFrame::opened(now);
    let lost = present(&mut frame, now).unwrap();
    frame.lost();
    assert!(!frame.ready() && frame.check_at().is_none(), "a lost device's frame never finishes");
    let next = present(&mut frame, now).unwrap();
    assert_ne!(next, lost);
    frame.step(FirstFrameEvent::Checked { finished: Some(lost), now });
    assert!(!frame.ready(), "the GPU finishing the earlier frame says nothing about this one");
    frame.step(FirstFrameEvent::Checked { finished: Some(next), now });
    assert!(frame.ready());
}

#[test]
fn a_hidden_frame_waits_for_the_gpu_without_drawing_again_until_it_gives_up() {
    let now = crate::time::now();
    let mut frame = FirstFrame::default();
    frame.prepare(now);
    assert!(!frame.request_reveal(false, false, now), "a reveal waits for the hidden frame");
    let (_, until) = frame.deadline().unwrap();
    let attempt = present(&mut frame, now).unwrap();
    assert_eq!(frame.deadline(), Some((until, until)), "no retry draws while the GPU works on the frame");
    frame.retry_at(now + Duration::from_millis(16));
    assert_eq!(frame.deadline(), Some((until, until)));
    frame.step(FirstFrameEvent::Checked { finished: Some(attempt), now });
    assert!(frame.pending() && frame.complete() && frame.deadline().is_none(), "the finished frame lands its preparation");

    let mut late = FirstFrame::default();
    late.prepare(now);
    let attempt = present(&mut late, now).unwrap();
    assert!(!late.expire() && !late.ready() && late.check_at().is_none(), "past the give-up the first frame stays hidden and reports");
    late.step(FirstFrameEvent::Checked { finished: Some(attempt), now: until });
    assert!(!late.ready(), "and the frame it stopped waiting on doesn't land it");
}

#[test]
fn a_frame_known_finished_lands_while_the_gpu_is_asked() {
    let now = crate::time::now();
    let mut frame = FirstFrame::opened(now);
    present(&mut frame, now).unwrap();
    frame.gpu_done();
    assert!(frame.ready() && frame.pending() && frame.check_at().is_none());
}

#[test]
fn on_ready_waits_for_a_presented_frame_past_its_fallback() {
    let now = crate::time::now();
    let fallback = now + crate::window::surface::win::READY_FALLBACK;
    let mut frame = FirstFrame::opened(now);
    let attempt = present(&mut frame, now).unwrap();
    assert!(!frame.ready_due(fallback + Duration::from_secs(5)), "the GPU working on the first frame holds on_ready past the fallback");
    frame.step(FirstFrameEvent::Checked { finished: Some(attempt), now: fallback });
    assert!(frame.pending() && frame.take_ready(), "the finished frame runs it");

    let mut lost = FirstFrame::opened(now);
    present(&mut lost, now).unwrap();
    lost.lost();
    assert!(lost.ready_due(fallback) && lost.take_ready(), "a frame given up gives the fallback back");
}

#[cfg(feature = "test-gpu-noop")]
#[test]
fn the_gpu_finishing_a_presented_frame_wakes_the_window_before_its_next_check() {
    let gpu = std::sync::Arc::new(crate::render::Gpu::test_noop());
    let now = crate::time::now();
    let mut frame = FirstFrame::opened(now);
    let mut finished = super::FinishedFlag::default();
    let (woke, wakes) = std::sync::mpsc::channel();
    frame.presented(now, &gpu, &mut finished, move || woke.send(()).unwrap());
    assert!(wakes.try_recv().is_err(), "nothing wakes before the device is polled");
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(wakes.try_recv().is_ok(), "the poll that sees the work finished wakes the window");
    assert!(frame.check(&gpu, &finished, now), "and the check it asks for at once lands the frame");
}
