use std::time::Duration;

use super::bare::colorref;
use super::{CloakEffect, CloakEvent, CloakState};

const DARK: [u8; 3] = [0x1c, 0x1c, 0x1e];
const LIGHT: [u8; 3] = [0xf2, 0xf2, 0xf7];

#[test]
fn a_window_whose_frame_is_late_shows_bare_in_its_background_until_the_frame_lands() {
    let now = crate::time::now();
    let until = now + Duration::from_secs(1);
    let (held, cloak) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: true });
    assert_eq!(cloak, CloakEffect::Cloak);
    assert_eq!(held.step(CloakEvent::Tick { now, background: Some(DARK) }), (held, CloakEffect::None), "not due yet");

    let (bare, shown) = held.step(CloakEvent::Tick { now: until, background: Some(DARK) });
    assert_eq!(bare, CloakState::Bare { background: DARK });
    assert_eq!(shown, CloakEffect::ShowBare { activate: true, background: DARK });
    assert_eq!(bare.step(CloakEvent::Tick { now: until, background: Some(DARK) }), (bare, CloakEffect::None), "unchanged background");

    let (bare, repaint) = bare.step(CloakEvent::Tick { now: until, background: Some(LIGHT) });
    assert_eq!(repaint, CloakEffect::Repaint { background: LIGHT }, "a theme change repaints it");

    assert_eq!(bare.step(CloakEvent::Lift), (CloakState::Lifted, CloakEffect::Clothe), "the first frame ends the painting");
    assert_eq!(bare.step(CloakEvent::Hidden), (CloakState::Lifted, CloakEffect::Clothe));
}

#[test]
fn a_frame_inside_the_cloak_never_shows_the_window_bare() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + Duration::from_secs(1), activate: false });
    assert_eq!(held.step(CloakEvent::Lift), (CloakState::Lifted, CloakEffect::Uncloak { activate: false }));
}

#[test]
fn the_background_reaches_gdi_as_bgr() {
    assert_eq!(colorref([0x20, 0x40, 0x80]), 0x0080_4020);
}

#[test]
fn a_transparent_window_whose_frame_is_late_shows_as_it_is() {
    let now = crate::time::now();
    let until = now + Duration::from_secs(1);
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: false });
    assert_eq!(held.step(CloakEvent::Tick { now: until, background: None }), (CloakState::Lifted, CloakEffect::Uncloak { activate: false }));
}

#[test]
fn each_show_waits_for_its_own_frame_and_paints_its_background_without_one() {
    let now = crate::time::now();
    let second = Duration::from_secs(1);
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + second, activate: false });
    let (shown, _) = held.step(CloakEvent::Lift);
    assert_eq!(shown, CloakState::Lifted, "the first show drew");

    let (hidden, _) = shown.step(CloakEvent::Hidden);
    let (again, cloak) = hidden.step(CloakEvent::Hold { until: now + 2 * second, activate: false });
    assert_eq!(cloak, CloakEffect::Cloak, "a show after a hide waits for a frame of its own");
    let (bare, shown_bare) = again.step(CloakEvent::Tick { now: now + 2 * second, background: Some(DARK) });
    assert_eq!(shown_bare, CloakEffect::ShowBare { activate: false, background: DARK }, "no frame for this show: its background, not what the last show drew");
    assert_eq!(bare.step(CloakEvent::Lift), (CloakState::Lifted, CloakEffect::Clothe));
}

#[test]
fn a_presented_frame_uncloaks_the_window_only_once_the_compositor_shows_it() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + Duration::from_secs(1), activate: true });
    let (landing, effect) = held.step(CloakEvent::Presented { now, present: Some(7) });
    assert_eq!(effect, CloakEffect::None, "still cloaked after the GPU finished it");
    assert!(matches!(landing, CloakState::Landing { present: Some(7), .. }));

    let later = now + Duration::from_millis(10);
    let (landing, effect) = landing.step(CloakEvent::Tick { now: later, background: Some(DARK) });
    assert_eq!(effect, CloakEffect::None, "not on screen yet, and not given up");
    assert_eq!(landing.step(CloakEvent::Landed), (CloakState::Lifted, CloakEffect::Uncloak { activate: true }));
}

#[test]
fn a_frame_the_compositor_never_shows_gives_up_after_landing_and_shows_bare() {
    let now = crate::time::now();
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + Duration::from_secs(1), activate: false });
    let (landing, _) = held.step(CloakEvent::Presented { now, present: None });
    let (bare, effect) = landing.step(CloakEvent::Tick { now: now + super::LANDING, background: Some(DARK) });
    assert_eq!(effect, CloakEffect::ShowBare { activate: false, background: DARK });
    assert_eq!(bare.step(CloakEvent::Presented { now, present: Some(8) }), (CloakState::Lifted, CloakEffect::Clothe), "the next frame ends the painting");

    let (landing, _) = held.step(CloakEvent::Presented { now, present: None });
    assert_eq!(landing.step(CloakEvent::Tick { now: now + super::LANDING, background: None }), (CloakState::Lifted, CloakEffect::Uncloak { activate: false }), "a transparent window shows as it is");
    assert_eq!(landing.step(CloakEvent::Hidden), (CloakState::Lifted, CloakEffect::Uncloak { activate: false }));
}
