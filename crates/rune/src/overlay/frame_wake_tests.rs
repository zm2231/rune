use std::time::Duration;

use super::*;
use crate::tooling::AppSpec;
use crate::{Cx, El, Tx};

#[derive(Default)]
struct State {
    timer: Option<Duration>,
    ambient: bool,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let root = crate::el().size(100.0, 40.0);
    if !s.ambient { return root; }
    root.child(crate::el().key("pulse").size(8.0, 8.0).fill(crate::Color::WHITE).cycle(crate::Cycle {
        period: 1.0, phase: 0.0, stops: &[(0.0, 0.2), (0.5, 1.0), (1.0, 0.2)], still: 0.2, fps: 20.0,
    }))
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    if let Some(after) = s.timer { tx.wake_after(after); }
    false
}

fn shown(state: State) -> Overlay<State> {
    let app = AppSpec { poll: Some(poll), ..AppSpec::new("frame wake", (100.0, 40.0), State::default, view) };
    let spec = OverlaySpec::new("frame wake", app.size, view).options(OverlayOptions::default());
    let (mut overlay, _) = Overlay::new(spec, state, &app);
    overlay.rt.set_system_reduced_motion(false);
    overlay.rt.set_viewport(app.size, 1.0);
    overlay.rt.wall_start = Some(crate::time::now());
    overlay.presence = Presence::Shown { occluded: false };
    overlay.rt.set_live_visible(true);
    overlay.rt.frame(0.0);
    overlay
}

#[test]
fn only_a_loop_step_that_sets_the_wake_is_a_frame_wake() {
    let looping = shown(State { timer: None, ambient: true });
    let step = looping.wake_deadline();
    assert!(step.is_some(), "the loop's next step wakes the overlay");
    assert_eq!(looping.frame_wake(), step, "and paces its frames");

    let timer = shown(State { timer: Some(Duration::from_millis(100)), ambient: false });
    assert!(timer.wake_deadline().is_some(), "an app timer wakes the overlay");
    assert_eq!(timer.frame_wake(), None, "without pacing a frame");

    let both = shown(State { timer: Some(Duration::from_millis(1)), ambient: true });
    assert!(both.rt.core().motion_wake_deadline().is_some(), "the loop still steps");
    assert!(both.wake_deadline() < crate::window::motion_wake_wall_core(both.rt.core()), "behind the sooner timer");
    assert_eq!(both.frame_wake(), None, "so the timer's wake isn't a frame's");
}
