//! Soft Radar rides the display link: a visible spinner asks for every display frame without a
//! timer of its own, and it costs no frames when it can't be seen or motion is reduced. Its dots'
//! sweep and phase are `feedback::radar`'s tests.

use rune::{Cx, El, Env, Runtime, col, el};
use rune_kit::{Kit, Spinner};

#[derive(Clone, Copy)]
struct S {
    y: f32,
    reduced: bool,
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    cx.reduced_motion(s.reduced);
    let k = Kit::neutral(true);
    col().key("root").size(200.0, 100.0).clip_soft(0.0).child(
        el().absolute(0.0, s.y).size(200.0, 20.0)
            .child(el().key("a").absolute(0.0, 0.0).child(Spinner::new().size(14.0).build(&k)))
            .child(el().key("b").absolute(40.0, 0.0).child(Spinner::new().size(16.0).build(&k))),
    )
}

#[test]
fn soft_radar_asks_for_every_display_frame_without_a_timer() {
    let mut rt = Runtime::new(S { y: 0.0, reduced: false }, view, (200.0, 100.0), Env::new(true, 2.0));
    assert!(rt.frame(0.0), "a visible spinner asks for display frames");
    assert_eq!(rt.wake_deadline(), None, "no separate timer: the display link drives it");
    // Half a second at 120 Hz: every frame keeps animating.
    for _ in 0..60 {
        assert!(rt.frame(1.0 / 120.0), "the spinner keeps the display link");
        assert_eq!(rt.wake_deadline(), None);
    }
}

#[test]
fn soft_radar_costs_no_frames_offscreen_or_under_reduced_motion() {
    for (label, s) in [("offscreen", S { y: 300.0, reduced: false }), ("reduced", S { y: 0.0, reduced: true })] {
        let mut rt = Runtime::new(s, view, (200.0, 100.0), Env::new(true, 2.0));
        assert!(!rt.frame(0.0), "{label}: asks for no frames");
        assert_eq!(rt.wake_deadline(), None, "{label}: arms no wake");
        assert!(!rt.frame(0.5), "{label}: still asks for none");
    }
}
