use std::time::Duration;

use super::{CHECK, CloakEffect, CloakEvent, CloakState, LANDING, Reveal, counted};

const DARK: [u8; 3] = [0x1c, 0x1c, 0x1e];
const LIGHT: [u8; 3] = [0xf2, 0xf2, 0xf7];
const SECOND: Duration = Duration::from_secs(1);

fn ms(n: u64) -> Duration { Duration::from_millis(n) }

#[test]
fn a_window_whose_frame_is_late_shows_bare_in_its_background_until_the_frame_lands() {
    let now = crate::time::now();
    let until = now + SECOND;
    let (held, cloak) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: true });
    assert_eq!(cloak, CloakEffect::Cloak);
    assert_eq!(held.step(CloakEvent::Tick { now, background: Some(DARK) }), (held, CloakEffect::None), "not due yet");

    let (bare, shown) = held.step(CloakEvent::Tick { now: until, background: Some(DARK) });
    assert_eq!(bare, CloakState::Bare { background: DARK });
    assert_eq!(shown, CloakEffect::ShowBare { activate: true, background: DARK });
    assert!(shown.shows_gpu_window(), "its next frame is drawn whole");
    assert_eq!(bare.step(CloakEvent::Tick { now: until, background: Some(DARK) }), (bare, CloakEffect::None), "unchanged background");

    let (bare, repaint) = bare.step(CloakEvent::Tick { now: until, background: Some(LIGHT) });
    assert_eq!(repaint, CloakEffect::Repaint { background: LIGHT }, "a theme change repaints it");

    assert_eq!(bare.step(CloakEvent::Lift), (CloakState::Lifted, CloakEffect::Clothe), "the first frame ends the painting");
    assert_eq!(bare.step(CloakEvent::Hidden), (CloakState::Lifted, CloakEffect::Clothe));
}

#[test]
fn a_cpu_frame_inside_the_cloak_uncloaks_without_asking_for_a_gpu_frame() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: false });
    let (lifted, effect) = held.step(CloakEvent::Lift);
    assert_eq!((lifted, effect), (CloakState::Lifted, CloakEffect::Uncloak { activate: false, why: Reveal::Covered }));
    assert!(!effect.shows_gpu_window());
}

#[test]
fn a_transparent_window_whose_frame_is_late_shows_as_it_is() {
    let now = crate::time::now();
    let until = now + SECOND;
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: false });
    assert_eq!(held.step(CloakEvent::Tick { now: until, background: None }), (CloakState::Lifted, CloakEffect::Uncloak { activate: false, why: Reveal::GaveUp }));
}

#[test]
fn each_show_waits_for_its_own_frame_and_paints_its_background_without_one() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: false });
    let (shown, _) = held.step(CloakEvent::Lift);
    let (hidden, _) = shown.step(CloakEvent::Hidden);
    let (again, cloak) = hidden.step(CloakEvent::Hold { until: now + 2 * SECOND, activate: false });
    assert_eq!(cloak, CloakEffect::Cloak, "a show after a hide waits for a frame of its own");
    let (bare, shown_bare) = again.step(CloakEvent::Tick { now: now + 2 * SECOND, background: Some(DARK) });
    assert_eq!(shown_bare, CloakEffect::ShowBare { activate: false, background: DARK }, "no frame for this show: its background, not what the last show drew");
    assert_eq!(bare.step(CloakEvent::Lift), (CloakState::Lifted, CloakEffect::Clothe));
}

#[test]
fn a_presented_frame_waits_for_the_gpu_then_uncloaks_once_the_compositor_takes_it() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: true });
    let (rendering, effect) = held.step(CloakEvent::Presented { now, frame: 1 });
    assert_eq!(effect, CloakEffect::None, "cloaked while the GPU works");
    assert_eq!(rendering.deadline(), Some(now + CHECK), "asks the GPU again soon, without waiting on it");
    assert!(!rendering.due(now) && rendering.due(now + CHECK));

    let (rendering, effect) = rendering.step(CloakEvent::Tick { now: now + CHECK, background: Some(DARK) });
    assert_eq!(effect, CloakEffect::None);
    assert_eq!(rendering.deadline(), Some(now + 2 * CHECK));

    let done = now + ms(10);
    let (landing, effect) = rendering.step(CloakEvent::Finished { now: done, frame: 1 });
    assert_eq!(effect, CloakEffect::None, "finished on the GPU is not yet on screen");
    assert_eq!(landing, CloakState::Landing { until: done + LANDING, check: done + CHECK, activate: true });
    let (lifted, effect) = landing.step(CloakEvent::Taken);
    assert_eq!((lifted, effect), (CloakState::Lifted, CloakEffect::Uncloak { activate: true, why: Reveal::Landed }));
    assert!(effect.shows_gpu_window(), "the frame after a landed uncloak is drawn whole too");
}

#[test]
fn a_frame_the_gpu_is_slow_to_finish_shows_the_window_bare_by_the_shows_deadline() {
    let now = crate::time::now();
    let until = now + SECOND;
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: false });
    let (rendering, _) = held.step(CloakEvent::Presented { now: now + ms(20), frame: 3 });
    let (bare, effect) = rendering.step(CloakEvent::Tick { now: until, background: Some(DARK) });
    assert_eq!(effect, CloakEffect::ShowBare { activate: false, background: DARK }, "a busy GPU can't hold the window past its show's deadline");
    assert_eq!(bare.step(CloakEvent::Finished { now: until + ms(200), frame: 3 }), (bare, CloakEffect::None), "the late answer changes nothing");
}

#[test]
fn landing_never_outlasts_the_shows_deadline() {
    let now = crate::time::now();
    let until = now + SECOND;
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: false });
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 1 });
    let done = until - ms(30);
    let (landing, _) = rendering.step(CloakEvent::Finished { now: done, frame: 1 });
    assert_eq!(landing.deadline(), Some(done + CHECK));
    assert_eq!(landing.step(CloakEvent::Tick { now: until - ms(1), background: Some(DARK) }).1, CloakEffect::None);
    assert_eq!(landing.step(CloakEvent::Tick { now: until, background: Some(DARK) }).1, CloakEffect::Uncloak { activate: false, why: Reveal::Finished }, "shows at the show's deadline, not 100 ms after the GPU finished");
    assert!(!landing.paints_at(until), "a finished frame shows rather than the background");
}

#[test]
fn a_finished_frame_the_compositor_doesnt_take_soon_shows_anyway() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: false });
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 1 });
    let (landing, _) = rendering.step(CloakEvent::Finished { now, frame: 1 });
    let (lifted, effect) = landing.step(CloakEvent::Tick { now: now + LANDING, background: Some(DARK) });
    assert_eq!((lifted, effect), (CloakState::Lifted, CloakEffect::Uncloak { activate: false, why: Reveal::Finished }), "the frame is done: it, not the background");
    assert!(effect.shows_gpu_window(), "its next frame is drawn whole");
    assert_eq!(landing.step(CloakEvent::Hidden), (CloakState::Lifted, CloakEffect::Uncloak { activate: false, why: Reveal::Hidden }));
}

#[test]
fn the_compositor_taking_the_frame_uncloaks_before_the_gpus_answer_is_seen() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: true });
    assert_eq!(held.step(CloakEvent::Taken), (held, CloakEffect::None), "a frame from before the show");
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 1 });
    assert_eq!(rendering.step(CloakEvent::Taken), (CloakState::Lifted, CloakEffect::Uncloak { activate: true, why: Reveal::Landed }));
}

#[test]
fn an_earlier_shows_gpu_answer_doesnt_move_a_new_show() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: false });
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 1 });
    let (hidden, effect) = rendering.step(CloakEvent::Hidden);
    assert_eq!(effect, CloakEffect::Uncloak { activate: false, why: Reveal::Hidden });
    let (held, _) = hidden.step(CloakEvent::Hold { until: now + 2 * SECOND, activate: false });
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 2 });
    assert_eq!(rendering.step(CloakEvent::Finished { now, frame: 1 }), (rendering, CloakEffect::None), "frame 1 belonged to the show before the hide");
}

#[test]
fn a_show_while_rendering_keeps_waiting_and_remembers_the_focus() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: false });
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 1 });
    let (rendering, effect) = rendering.step(CloakEvent::Hold { until: now + 2 * SECOND, activate: true });
    assert_eq!(effect, CloakEffect::None);
    assert_eq!(rendering.step(CloakEvent::Taken).1, CloakEffect::Uncloak { activate: true, why: Reveal::Landed });
}

#[test]
fn frame_counts_compare_across_the_wrap() {
    assert!(counted(7, 7));
    assert!(counted(8, 7));
    assert!(!counted(6, 7));
    assert!(counted(2, u32::MAX), "a count that wrapped is later");
    assert!(!counted(u32::MAX, 2));
}

#[test]
fn making_the_gpu_moves_a_held_shows_deadline_but_not_a_presented_ones() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + SECOND, activate: false });
    let (held, _) = held.step(CloakEvent::Extend { until: now + 2 * SECOND });
    assert_eq!(held.deadline(), Some(now + 2 * SECOND));
    let (rendering, _) = held.step(CloakEvent::Presented { now, frame: 1 });
    assert_eq!(rendering.step(CloakEvent::Extend { until: now + 3 * SECOND }), (rendering, CloakEffect::None));
}
