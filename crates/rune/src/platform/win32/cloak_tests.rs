use std::time::Duration;

use super::bare::colorref;
use super::{CloakEffect, CloakEvent, CloakState};

const DARK: [u8; 3] = [0x1c, 0x1c, 0x1e];
const LIGHT: [u8; 3] = [0xf2, 0xf2, 0xf7];

#[test]
fn a_window_whose_frame_is_late_shows_bare_in_its_background_until_the_frame_lands() {
    let now = crate::time::now();
    let until = now + Duration::from_secs(1);
    let (held, cloak) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: true, first: true });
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
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until: now + Duration::from_secs(1), activate: false, first: true });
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
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: false, first: true });
    assert_eq!(held.step(CloakEvent::Tick { now: until, background: None }), (CloakState::Lifted, CloakEffect::Uncloak { activate: false }));
}

#[test]
fn a_window_shown_again_is_not_painted_over_what_it_drew_before() {
    let now = crate::time::now();
    let until = now + Duration::from_secs(1);
    let (held, _) = CloakState::Lifted.step(CloakEvent::Hold { until, activate: false, first: false });
    assert_eq!(held.step(CloakEvent::Tick { now: until, background: Some(DARK) }), (CloakState::Lifted, CloakEffect::Uncloak { activate: false }));
}
