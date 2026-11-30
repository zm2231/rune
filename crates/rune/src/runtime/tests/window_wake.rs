use super::*;


#[test]
fn window_frame_requests_take_the_change_spring() {
    let mut rt = Runtime::new((), |_: &(), _: &mut Cx<()>| el(), (100.0, 100.0), Env::new(true, 1.0));
    let spring = |rt: &mut Runtime<()>, f: fn(&mut Tx)| {
        rt.update(move |_, tx| f(tx));
        rt.host.window_frame.take().unwrap().spring
    };
    assert_eq!(spring(&mut rt, |tx| tx.resize_window((1.0, 2.0))), Some(crate::tok::motion::DEFAULT));
    assert_eq!(spring(&mut rt, |tx| { tx.motion(crate::tok::motion::SNAP); tx.resize_window((1.0, 2.0)) }), Some(crate::tok::motion::SNAP));
    assert_eq!(spring(&mut rt, |tx| { tx.instant(); tx.resize_window((1.0, 2.0)) }), None);
    assert_eq!(spring(&mut rt, |tx| tx.resize_window_instant((1.0, 2.0))), None);
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert_eq!(spring(&mut rt, |tx| tx.resize_window((1.0, 2.0))), None);
    rt.update(|_, tx| { tx.resize_window((1.0, 2.0)); tx.center_window(); });
    let request = rt.host.window_frame.take().unwrap();
    assert_eq!((request.size, request.center), (Some((1.0, 2.0)), true));
}

#[test]
fn a_window_resize_step_keeps_springs_and_flights_going() {
    fn view(grown: &bool, _: &mut Cx<bool>) -> El {
        let tile = || el().key("tile").matched("tile").size(40.0, 40.0).fill(Color::WHITE);
        let (mut left, mut right) = (el().key("left").size(100.0, 60.0), el().key("right").size(100.0, 60.0).ml(150.0));
        if *grown { right = right.child(tile()) } else { left = left.child(tile()) }
        col().key("root").w_full().h_full()
            .child(el().key("box").size(50.0, if *grown { 150.0 } else { 50.0 }).fill(Color::WHITE))
            .child(left).child(right)
            .child(crate::el::spacer())
            .child(el().key("bar").w_full().h(20.0).fill(Color::WHITE))
    }
    let resize = |user: bool| {
        let mut rt = Runtime::new(false, view, (300.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|grown, tx| { *grown = true; tx.resize_window((300.0, 600.0)) });
        rt.frame(1.0 / 60.0);
        rt.host.window_frame.take();
        if user { rt.set_viewport((300.0, 450.0), 1.0) } else { rt.step_viewport((300.0, 450.0), 1.0) }
        rt.frame(1.0 / 60.0);
        rt
    };
    let rt = resize(false);
    let rect = |rt: &Runtime<bool>, key: &str| rt.presented(key).unwrap().0;
    let h = rect(&rt, "box")[3];
    assert!(h > 50.0 && h < 150.0, "the box's spring keeps going: {h}");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("tile") && e.moving), "the tile is still in flight");
    let x = rect(&rt, "tile")[0];
    assert!(x > 0.0 && x < 150.0, "mid-flight: {x}");
    assert_eq!(rect(&rt, "bar")[1], 430.0, "content at rest follows the window");
    assert_eq!(rect(&resize(true), "box")[3], 150.0, "a user's resize lands running motion");
}

#[test]
fn a_window_that_fits_its_content_refits_after_a_user_resize() {
    fn view(_: &(), _: &mut Cx<()>) -> El { col().key("root").w_full().child(el().size(100.0, 90.0)) }
    let mut rt = Runtime::new((), view, (300.0, 400.0), Env::new(true, 1.0));
    rt.host.set_fit_height(true);
    let height = rt.content_height();
    rt.set_viewport((300.0, height), 1.0);
    rt.frame(0.0);
    rt.host.window_frame.take();
    // Mid-move, the window's own frame changes aren't a user's resize.
    rt.set_viewport((300.0, height + 40.0), 1.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.host.window_frame.take().is_none());
    rt.host.window_resting = true;
    rt.set_viewport((300.0, height + 100.0), 1.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.host.window_frame.take().and_then(|r| r.size), Some((300.0, height)));
}

/// A window that fits its content, and grew while hidden, learns its new height before it
/// shows: its first frame isn't clipped, then resized in view.
#[test]
fn a_hidden_window_that_fits_its_content_learns_its_height_before_it_shows() {
    fn view(s: &(usize, bool), _: &mut Cx<(usize, bool)>) -> El {
        col().key("root").w_full().children((0..s.0).map(|_| el().size(100.0, 40.0)))
    }
    let mut rt = Runtime::new((1, false), view, (300.0, 400.0), Env::new(true, 1.0));
    rt.host.set_fit_height(true);
    let height = rt.content_height();
    rt.set_viewport((300.0, height), 1.0);
    rt.frame(0.0);
    rt.host.window_frame.take();
    assert!(!rt.build_for_show(), "unchanged, the last frame still shows it");
    rt.poll = Some(|s: &mut (usize, bool), _, _: &mut Tx| {
        if !std::mem::take(&mut s.1) { return false; }
        s.0 += 1;
        true
    });
    rt.state.1 = true;
    let commits = rt.stats.commits;
    assert!(rt.poll_hidden());
    assert!(rt.host.window_frame.is_none() && rt.stats.commits == commits, "hidden, nothing builds yet");
    assert!(rt.build_for_show());
    let request = rt.host.window_frame.take().expect("the new height, before the window shows");
    assert_eq!(request.size, Some((300.0, 80.0)));
    assert!(!request.animate, "it opens at that height");
    rt.set_viewport((300.0, 80.0), 1.0);
    rt.frame(0.0);
    assert_eq!(rt.stats.commits, commits + 1, "the first frame shown has nothing left to build");
    assert!(rt.host.window_frame.is_none());
}

#[test]
fn timed_wakes_are_exact_coalesced_and_do_not_commit_or_animate() {
    use std::time::Duration;
    fn view(_: &Vec<f64>, cx: &mut Cx<Vec<f64>>) -> El {
        cx.time_scale(0.1);
        el()
    }
    fn poll(seen: &mut Vec<f64>, clock: f64, tx: &mut Tx) -> bool {
        seen.push(clock);
        if clock == 0.0 {
            tx.wake_after(Duration::from_millis(250));
            tx.wake_after(Duration::from_millis(250));
            tx.wake_after(Duration::from_millis(375));
        }
        false
    }
    let mut rt = Runtime::new(Vec::new(), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    assert!(!rt.frame(0.0));
    assert_eq!(rt.frame.wake_deadlines(), [0.25, 0.375]);
    assert!(!rt.frame(0.5));
    assert_eq!(rt.state, [0.0, 0.25, 0.375, 0.5]);
    assert_eq!(rt.commit.commits, 1);
    assert_eq!(rt.wake_deadline(), None);
    assert!((rt.t - 0.05).abs() < 1e-8);
}

#[test]
fn wakes_a_poll_keeps_asking_for_collapse_to_one_poll_a_frame() {
    use std::time::Duration;
    // (polls this frame, delay each poll asks for)
    fn poll(s: &mut (usize, f64), _: f64, tx: &mut Tx) -> bool {
        s.0 += 1;
        tx.wake_after(Duration::from_secs_f64(s.1));
        false
    }
    // A wake every frame, a wake that lands between frames, a save timer that rearms on
    // every poll, and one that lands just past a frame boundary.
    for delay in [0.0, 1.0 / 60.0, 1.0 / 120.0, 0.505, 0.5] {
        fn view(_: &(usize, f64), _: &mut Cx<(usize, f64)>) -> El { el() }
        let mut rt = Runtime::new((0, delay), view, (100.0, 100.0), Env::new(true, 1.0));
        rt.poll = Some(poll);
        for frame in 0..1000 {
            rt.state.0 = 0;
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.0, 1, "delay {delay}: frame {frame} polled {} times", rt.state.0);
        }
        assert!(rt.frame.wake_deadlines().len() <= 32, "delay {delay}: {} deadlines pending", rt.frame.wake_deadlines().len());
    }
}

fn busy_then_idle(poll: fn(&mut (usize, f64), f64, &mut Tx) -> bool) -> Runtime<(usize, f64)> {
    fn view(_: &(usize, f64), _: &mut Cx<(usize, f64)>) -> El { el() }
    let mut rt = Runtime::new((0, 0.0), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    for _ in 0..10 {
        rt.update(|s, tx| tx.wake_at(s.1));
        rt.frame(0.03);
    }
    rt.frame(1.5 - rt.clock());
    rt.state.0 = 0;
    rt.frame(5.0);
    rt
}

#[test]
fn a_poll_asking_wake_at_on_a_fixed_schedule_keeps_its_cadence_after_a_busy_stretch() {
    fn poll(s: &mut (usize, f64), clock: f64, tx: &mut Tx) -> bool {
        s.0 += 1;
        while s.1 <= clock {
            s.1 += 0.25;
        }
        tx.wake_at(s.1);
        false
    }
    let rt = busy_then_idle(poll);
    assert_eq!(rt.state.0, 20, "four polls a second");
    assert!(rt.frame.app_wake_count() <= 1, "{} wakes pending", rt.frame.app_wake_count());
    assert!(!rt.frame.polls_stacking());
}

#[test]
fn a_poll_asking_wake_after_on_every_run_stacks_its_wakes() {
    fn poll(s: &mut (usize, f64), _: f64, tx: &mut Tx) -> bool {
        s.0 += 1;
        tx.wake_after(std::time::Duration::from_millis(250));
        false
    }
    let rt = busy_then_idle(poll);
    assert!(rt.state.0 > 20, "each early poll's wake still fires: {} polls", rt.state.0);
    assert!(rt.frame.app_wake_count() > 1);
    assert!(rt.frame.polls_stacking());
}

#[test]
fn a_wake_at_asked_again_for_the_same_instant_adds_nothing() {
    fn view(_: &Vec<f64>, _: &mut Cx<Vec<f64>>) -> El { el() }
    fn poll(polls: &mut Vec<f64>, clock: f64, _: &mut Tx) -> bool {
        polls.push((clock * 1000.0).round() / 1000.0);
        false
    }
    let mut rt = Runtime::new(Vec::new(), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt.update(|_, tx| tx.wake_at(0.7));
    rt.frame(0.1);
    rt.update(|_, tx| tx.wake_at(0.7));
    rt.frame(0.13);
    rt.update(|_, tx| tx.wake_at(0.7));
    rt.frame(0.0);
    assert_eq!(rt.frame.wake_deadlines(), [0.7]);
    rt.state.clear();
    rt.frame(1.0);
    assert_eq!(rt.state, [0.7, 1.23], "one poll at the deadline, and the step's own");
}

#[test]
fn a_wake_at_nan_or_infinity_never_wakes() {
    fn view(_: &(), _: &mut Cx<()>) -> El { el() }
    let mut rt = Runtime::new((), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.wake_at(0.4));
    rt.update(|_, tx| tx.wake_at(f64::NAN));
    rt.update(|_, tx| tx.wake_at(f64::INFINITY));
    rt.frame(0.1);
    assert_eq!(rt.wake_deadline(), Some(0.4), "only the reachable deadline waits");
    rt.frame(0.3);
    assert_eq!(rt.wake_deadline(), None, "nothing waits forever");
}

#[test]
fn a_zero_wake_does_not_hide_a_later_wake_in_a_coarse_frame() {
    use std::time::Duration;
    fn poll(s: &mut Vec<f64>, now: f64, tx: &mut Tx) -> bool {
        s.push((now * 1000.0).round() / 1000.0);
        if s.len() == 1 {
            tx.wake_after(Duration::ZERO);
            tx.wake_after(Duration::from_millis(50));
        }
        false
    }
    fn view(_: &Vec<f64>, _: &mut Cx<Vec<f64>>) -> El { el() }
    let mut rt = Runtime::new(Vec::new(), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt.frame(0.1);
    assert_eq!(rt.state, [0.0, 0.017, 0.05, 0.1]);
}

#[test]
fn timed_wakes_from_handlers_survive_transaction_merging() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        el().key("button").size(100.0, 100.0).on_press_tx(|_: &mut (), tx| {
            tx.wake_after(std::time::Duration::from_millis(250));
        })
    }
    let mut rt = Runtime::new((), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.pointer_down(10.0, 10.0);
    rt.pointer_up(10.0, 10.0);
    rt.frame(0.1);
    assert_eq!(rt.wake_deadline(), Some(0.35));
    rt.frame(0.25);
    assert_eq!(rt.wake_deadline(), None);
}

#[test]
fn a_titlebar_inset_change_rebuilds_the_view() {
    fn view(_: &(), cx: &mut Cx<()>) -> El {
        crate::row().size(300.0, 40.0).child(el().key("leading").w(cx.titlebar_inset())).child(el().key("title").size(50.0, 20.0))
    }
    let x = |rt: &Runtime<()>| rt.presented("title").unwrap().0[0];
    let mut rt = Runtime::new((), view, (300.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(x(&rt), 0.0, "no traffic lights by default");
    rt.set_titlebar_inset(crate::Chrome::DEFAULT.titlebar_inset());
    rt.frame(0.1);
    rt.frame(5.0);
    assert_eq!(x(&rt), 67.0, "AppKit's default lights end at 7 + 2 × 23 + 14");
    rt.set_titlebar_inset(0.0);
    rt.frame(5.1);
    rt.frame(10.0);
    assert_eq!(x(&rt), 0.0, "full screen hides them");
    let titled = crate::Chrome { full_size_content: false, ..crate::Chrome::DEFAULT };
    assert_eq!(titled.titlebar_inset(), 0.0);
}

#[test]
fn a_new_system_accent_rebuilds_the_view_and_its_memos() {
    // Widths stand in for colours: the view draws what it read.
    fn view(_: &(), cx: &mut Cx<()>) -> El {
        let (accent, focus) = (cx.accent(), cx.focus_color());
        crate::row().size(300.0, 40.0)
            .child(el().key("accent").size(accent.g * 100.0, 10.0))
            .child(crate::memo("ring", 0, || el().key("ring").size(focus.a * 100.0, 10.0)))
    }
    let mut rt = Runtime::new((), view, (300.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let w = |rt: &Runtime<()>, key: &str| (rt.presented(key).unwrap().0[2] * 10.0).round() / 10.0;
    assert_eq!((w(&rt, "accent"), w(&rt, "ring")), (23.1, 50.0), "macOS's dark blue, rings at 50%");
    let pink = crate::Color { r: 1.0, g: 0.2, b: 0.6, a: 1.0 };
    rt.set_system_accent(crate::SystemAccent::new(pink, pink).with_focus(pink, pink.alpha(0.7)));
    rt.frame(0.1);
    rt.frame(5.0);
    assert_eq!((w(&rt, "accent"), w(&rt, "ring")), (20.0, 70.0));
}

#[test]
fn a_new_system_scroll_bar_setting_rebuilds_the_view_and_its_memos() {
    fn view(_: &(), cx: &mut Cx<()>) -> El {
        let overlay = cx.overlay_scroll_bars();
        crate::row().size(300.0, 40.0)
            .child(el().key("cx").size(if overlay { 20.0 } else { 80.0 }, 10.0))
            .child(crate::memo("memo", 0, || {
                let scoped = crate::system_scroll_bars().is_overlay(crate::system_scroller_overlay());
                el().size(if scoped { 30.0 } else { 90.0 }, 10.0)
            }))
    }
    let mut rt = Runtime::new((), view, (300.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let w = |rt: &Runtime<()>, key: &str| rt.presented(key).unwrap().0[2];
    let classic = if cfg!(target_os = "ios") { (20.0, 30.0) } else { (80.0, 90.0) };
    assert_eq!((w(&rt, "cx"), w(&rt, "memo")), (20.0, 30.0), "headless defaults to WhenScrolling");
    rt.set_system_scroll_bars(crate::ScrollBars::Always);
    rt.frame(5.0);
    assert_eq!((w(&rt, "cx"), w(&rt, "memo")), classic, "iOS scroll bars always overlay");
    rt.set_system_scroll_bars(crate::ScrollBars::Automatic);
    rt.set_system_scroller_overlay(true);
    rt.frame(5.0);
    assert_eq!((w(&rt, "cx"), w(&rt, "memo")), (20.0, 30.0));
    rt.set_system_scroller_overlay(false);
    rt.frame(5.0);
    assert_eq!((w(&rt, "cx"), w(&rt, "memo")), classic);
}

#[test]
fn drag_resize_window_populates_frame_request_and_merges_with_resize_window() {
    use crate::{Phase, ResizeEdge};
    fn view(_: &(), _: &mut Cx<()>) -> El {
        el().key("grip").size(40.0, 40.0).on_drag(|_: &mut (), d, tx| {
            if d.phase == Phase::Down {
                tx.drag_resize_window(ResizeEdge::SouthEast);
            }
        })
    }
    let mut rt = Runtime::new((), view, (200.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.host.window_frame.is_none());

    // Triggered from on_drag Phase::Down on a custom grip.
    rt.pointer_move(20.0, 20.0);
    rt.pointer_down(20.0, 20.0);
    rt.frame(1.0 / 60.0);
    let req = rt.host.window_frame.take().expect("drag_resize_window request");
    assert_eq!(req.resize_drag, Some(ResizeEdge::SouthEast));
    assert_eq!(req.size, None);
    assert!(!req.center);
    rt.pointer_up(20.0, 20.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.host.window_frame.is_none(), "Phase::Up does not re-emit resize_drag");

    // Merges cleanly with resize_window and center_window; later drag_resize_window wins.
    rt.update(|_, tx| {
        tx.resize_window((640.0, 480.0));
        tx.drag_resize_window(ResizeEdge::East);
        tx.center_window();
        tx.drag_resize_window(ResizeEdge::NorthWest);
    });
    let merged = rt.host.window_frame.take().expect("merged frame request");
    assert_eq!(merged.size, Some((640.0, 480.0)));
    assert!(merged.center);
    assert_eq!(merged.resize_drag, Some(ResizeEdge::NorthWest));
}

#[test]
fn maximized_and_full_screen_state_rebuilds_view_and_memos_only_on_confirmed_change() {
    use std::cell::Cell;
    use std::rc::Rc;

    struct Counters {
        view_builds: Rc<Cell<usize>>,
        memo_builds: Rc<Cell<usize>>,
        cleared_maximized: Rc<Cell<bool>>,
        cleared_full_screen: Rc<Cell<bool>>,
    }

    fn view(c: &Counters, cx: &mut Cx<Counters>) -> El {
        c.view_builds.set(c.view_builds.get() + 1);
        let max = cx.is_maximized();
        let full = cx.is_full_screen();
        let mut sub = cx.retype::<()>();
        sub.clear_chrome();
        c.cleared_maximized.set(sub.is_maximized());
        c.cleared_full_screen.set(sub.is_full_screen());
        let memo_builds = c.memo_builds.clone();
        crate::row().size(300.0, 40.0)
            .child(el().key("max").size(if max { 80.0 } else { 20.0 }, 10.0))
            .child(el().key("full").size(if full { 90.0 } else { 30.0 }, 10.0))
            .child(crate::memo("memo-state", 0, move || {
                memo_builds.set(memo_builds.get() + 1);
                el().size(if max { 60.0 } else { 10.0 } + if full { 5.0 } else { 0.0 }, 10.0)
            }))
    }

    let view_builds = Rc::new(Cell::new(0));
    let memo_builds = Rc::new(Cell::new(0));
    let cleared_maximized = Rc::new(Cell::new(true));
    let cleared_full_screen = Rc::new(Cell::new(true));
    let mut rt = Runtime::new(
        Counters {
            view_builds: view_builds.clone(),
            memo_builds: memo_builds.clone(),
            cleared_maximized: cleared_maximized.clone(),
            cleared_full_screen: cleared_full_screen.clone(),
        },
        view,
        (300.0, 40.0),
        Env::new(true, 1.0),
    );
    let w = |rt: &Runtime<Counters>, key: &str| rt.presented(key).unwrap().0[2];
    rt.frame(0.0);
    assert_eq!((w(&rt, "max"), w(&rt, "full"), w(&rt, "memo-state")), (20.0, 30.0, 10.0));
    assert_eq!((view_builds.get(), memo_builds.get()), (1, 1));

    // Fire-and-forget requests never flip Cx::is_maximized or Cx::is_full_screen optimistically.
    rt.update(|_, tx| {
        tx.toggle_maximized();
        tx.set_full_screen(true);
    });
    rt.frame(1.0);
    assert_eq!((w(&rt, "max"), w(&rt, "full"), w(&rt, "memo-state")), (20.0, 30.0, 10.0));

    // Setting the already-current state does not mark dirty or rebuild the view or memo.
    let builds_before = (view_builds.get(), memo_builds.get());
    rt.set_maximized(false);
    rt.set_full_screen(false);
    assert!(!rt.core().stale());
    rt.frame(2.0);
    assert_eq!((view_builds.get(), memo_builds.get()), builds_before);

    // Confirmed OS maximize rebuilds the view and invalidates the memo.
    rt.set_maximized(true);
    assert!(rt.core().stale());
    rt.frame(3.0);
    rt.frame(8.0);
    assert_eq!((w(&rt, "max"), w(&rt, "full"), w(&rt, "memo-state")), (80.0, 30.0, 60.0));
    assert_eq!((view_builds.get(), memo_builds.get()), (builds_before.0 + 1, builds_before.1 + 1));
    assert!(!cleared_maximized.get(), "clear_chrome resets is_maximized for staged subviews");

    // Repeating true is a no-op.
    let builds_max = (view_builds.get(), memo_builds.get());
    rt.set_maximized(true);
    assert!(!rt.core().stale());
    rt.frame(9.0);
    assert_eq!((view_builds.get(), memo_builds.get()), builds_max);

    // Confirmed OS full screen rebuilds the view and invalidates the memo.
    rt.set_full_screen(true);
    assert!(rt.core().stale());
    rt.frame(10.0);
    rt.frame(15.0);
    assert_eq!((w(&rt, "max"), w(&rt, "full"), w(&rt, "memo-state")), (80.0, 90.0, 65.0));
    assert_eq!((view_builds.get(), memo_builds.get()), (builds_max.0 + 1, builds_max.1 + 1));
    assert!(!cleared_full_screen.get(), "clear_chrome resets is_full_screen for staged subviews");

    // Exiting both restores both view and memo back to false.
    rt.set_maximized(false);
    rt.set_full_screen(false);
    rt.frame(16.0);
    rt.frame(21.0);
    assert_eq!((w(&rt, "max"), w(&rt, "full"), w(&rt, "memo-state")), (20.0, 30.0, 10.0));
    assert_eq!((view_builds.get(), memo_builds.get()), (builds_max.0 + 2, builds_max.1 + 2));
}

#[test]
fn full_screen_transition_and_failed_revert_keep_inset_and_memo_in_sync() {
    use std::cell::Cell;
    use std::rc::Rc;

    struct State {
        builds: Rc<Cell<usize>>,
        memo_builds: Rc<Cell<usize>>,
    }

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        s.builds.set(s.builds.get() + 1);
        let full = cx.is_full_screen();
        let inset = cx.titlebar_inset();
        let memo_builds = s.memo_builds.clone();
        crate::row().size(300.0, 40.0)
            .child(el().key("inset").size(inset.max(1.0), 10.0))
            .child(crate::memo("titlebar", 0, move || {
                memo_builds.set(memo_builds.get() + 1);
                el().size(if full { 120.0 } else { 40.0 } + inset, 10.0)
            }))
    }

    let builds = Rc::new(Cell::new(0));
    let memo_builds = Rc::new(Cell::new(0));
    let mut rt = Runtime::new(
        State { builds: builds.clone(), memo_builds: memo_builds.clone() },
        view,
        (300.0, 40.0),
        Env::new(true, 1.0),
    );
    let inset = crate::Chrome::DEFAULT.titlebar_inset();
    rt.set_titlebar_inset(inset);
    rt.frame(0.0);
    assert_eq!(rt.presented("inset").unwrap().0[2], inset);
    assert_eq!(rt.presented("titlebar").unwrap().0[2], 40.0 + inset);

    // Transition start (WillEnter): full_screen flips true and titlebar_inset drops to 0.
    rt.set_full_screen(true);
    rt.set_titlebar_inset(0.0);
    assert!(rt.core().stale());
    rt.frame(1.0);
    rt.frame(6.0);
    assert_eq!(rt.presented("inset").unwrap().0[2], 1.0);
    assert_eq!(rt.presented("titlebar").unwrap().0[2], 120.0);
    assert_eq!((builds.get(), memo_builds.get()), (2, 2));

    // Failed enter revert (DidExit / Sync): both flip back and re-run view and memo.
    rt.set_full_screen(false);
    rt.set_titlebar_inset(inset);
    assert!(rt.core().stale());
    rt.frame(7.0);
    rt.frame(12.0);
    assert_eq!(rt.presented("inset").unwrap().0[2], inset);
    assert_eq!(rt.presented("titlebar").unwrap().0[2], 40.0 + inset);
    assert_eq!((builds.get(), memo_builds.get()), (3, 3));
}

#[test]
fn full_screen_top_inset_defaults_zero_rebuilds_view_and_memos_and_scales_with_zoom() {
    use std::cell::Cell;
    use std::rc::Rc;

    struct State {
        builds: Rc<Cell<usize>>,
        memo_builds: Rc<Cell<usize>>,
        seen_method: Rc<Cell<f32>>,
        seen_field: Rc<Cell<f32>>,
        zoom: f32,
    }

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        cx.zoom(s.zoom);
        s.builds.set(s.builds.get() + 1);
        let top = cx.full_screen_top_inset();
        s.seen_method.set(top);
        s.seen_field.set(cx.chrome_insets().top);
        let memo_builds = s.memo_builds.clone();
        crate::col().size(300.0, 200.0).pt(top)
            .child(crate::memo("header", 0, move || {
                memo_builds.set(memo_builds.get() + 1);
                el().size(300.0, 32.0 + top)
            }))
    }

    let builds = Rc::new(Cell::new(0));
    let memo_builds = Rc::new(Cell::new(0));
    let seen_method = Rc::new(Cell::new(-1.0));
    let seen_field = Rc::new(Cell::new(-1.0));
    let mut rt = Runtime::new(
        State {
            builds: builds.clone(),
            memo_builds: memo_builds.clone(),
            seen_method: seen_method.clone(),
            seen_field: seen_field.clone(),
            zoom: 1.0,
        },
        view,
        (300.0, 200.0),
        Env::new(true, 1.0),
    );

    // Defaults to 0.0 outside full screen.
    rt.frame(0.0);
    assert_eq!(rt.full_screen_top_inset(), 0.0);
    assert_eq!(seen_method.get(), 0.0);
    assert_eq!(seen_field.get(), 0.0);
    assert_eq!(rt.presented("header").unwrap().0[1], 0.0);
    assert_eq!((builds.get(), memo_builds.get()), (1, 1));

    // Menu bar reveal updates both Cx::full_screen_top_inset() and Cx::chrome_insets().top,
    // marks the runtime stale, re-runs the view, and invalidates memos.
    rt.set_full_screen(true);
    rt.set_full_screen_top_inset(52.0);
    assert!(rt.core().stale());
    rt.frame(1.0);
    rt.frame(6.0);
    assert_eq!(rt.full_screen_top_inset(), 52.0);
    assert_eq!(seen_method.get(), 52.0);
    assert_eq!(seen_field.get(), 52.0);
    assert_eq!(rt.presented("header").unwrap().0[1], 52.0);
    assert_eq!((builds.get(), memo_builds.get()), (2, 2));

    // Setting the same value is a no-op (does not dirty or rebuild).
    rt.set_full_screen_top_inset(52.0);
    assert!(!rt.core().stale());

    // Zoom divides window points into view points, matching titlebar_inset and chrome_insets.
    rt.update(|s, _| s.zoom = 2.0);
    rt.frame(7.0);
    rt.frame(12.0);
    assert_eq!(seen_method.get(), 26.0);
    assert_eq!(seen_field.get(), 26.0);

    // Setting via ChromeInsets::with_top updates both accessors and invalidates memos.
    rt.update(|s, _| s.zoom = 1.0);
    rt.set_chrome_insets(crate::ChromeInsets::default().with_top(28.0));
    assert!(rt.core().stale());
    rt.frame(13.0);
    rt.frame(18.0);
    assert_eq!(rt.full_screen_top_inset(), 28.0);
    assert_eq!(seen_method.get(), 28.0);
    assert_eq!(seen_field.get(), 28.0);

    // Negative and non-finite inputs clamp to 0.0 and return content to y = 0.
    rt.set_full_screen_top_inset(-12.0);
    rt.frame(19.0);
    rt.frame(24.0);
    assert_eq!(rt.full_screen_top_inset(), 0.0);
    assert_eq!(seen_method.get(), 0.0);
    assert_eq!(rt.presented("header").unwrap().0[1], 0.0);

    rt.set_full_screen_top_inset(f32::NAN);
    assert!(!rt.core().stale());
    assert_eq!(rt.full_screen_top_inset(), 0.0);
}

#[test]
fn a_handler_that_queues_work_or_requests_a_poll_has_its_work_polled_in_the_same_frame() {
    #[derive(Default)]
    struct App { queued: Vec<u32>, done: Vec<u32>, request: bool }
    fn view(_: &App, _: &mut Cx<App>) -> El {
        el().key("go").size(40.0, 40.0).on_press_tx(|s: &mut App, tx: &mut Tx| {
            s.queued.push(1);
            if s.request { tx.request_poll(); }
        })
    }
    fn poll(s: &mut App, _: f64, _: &mut Tx) -> bool {
        let any = !s.queued.is_empty();
        s.done.append(&mut s.queued);
        any
    }
    for request in [false, true] {
        let mut rt = Runtime::new(App { request, ..App::default() }, view, (100.0, 100.0), Env::new(true, 1.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.done, [1], "request={request}: work queued by a mutating press is polled in the same frame");
        assert!(rt.state.queued.is_empty());
        assert_eq!(rt.wake_deadline(), None, "request={request}: no extra wake is left armed");
    }
}

#[test]
fn tx_window_maximized_follows_confirmed_state_across_update_poll_and_handlers() {
    #[derive(Default)]
    struct Seen {
        view: bool,
        update: bool,
        poll: bool,
        press: bool,
    }
    fn view(_: &Seen, cx: &mut Cx<Seen>) -> El {
        let max = cx.is_maximized();
        el().key("btn").size(60.0, 40.0).on_press_tx(move |s: &mut Seen, tx: &mut Tx| {
            s.view = max;
            s.press = tx.window_maximized();
        })
    }
    fn poll(s: &mut Seen, _: f64, tx: &mut Tx) -> bool {
        s.poll = tx.window_maximized();
        false
    }

    let mut rt = Runtime::new(Seen::default(), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);

    // Default headless state is false across update, poll, and handlers.
    rt.update(|s, tx| s.update = tx.window_maximized());
    rt.pointer_down(30.0, 20.0);
    rt.pointer_up(30.0, 20.0);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.view && !rt.state.update && !rt.state.poll && !rt.state.press);

    // Fire-and-forget toggle_maximized never flips Tx::window_maximized optimistically.
    rt.update(|s, tx| {
        tx.toggle_maximized();
        s.update = tx.window_maximized();
    });
    assert!(!rt.state.update);
    rt.update(|s, tx| s.update = tx.window_maximized());
    assert!(!rt.state.update);

    // Confirmed OS maximize updates Tx::window_maximized in update, poll, and element handlers.
    rt.set_maximized(true);
    rt.update(|s, tx| s.update = tx.window_maximized());
    assert!(rt.state.update, "update sees confirmed maximized state immediately");
    rt.frame(2.0 / 60.0);
    assert!(rt.state.poll, "poll sees confirmed maximized state");
    rt.pointer_down(30.0, 20.0);
    rt.pointer_up(30.0, 20.0);
    rt.frame(3.0 / 60.0);
    assert!(rt.state.view && rt.state.press, "element handler and Cx::is_maximized agree");

    // Restoring flips every reader back to false.
    rt.set_maximized(false);
    rt.update(|s, tx| s.update = tx.window_maximized());
    assert!(!rt.state.update);
    rt.frame(4.0 / 60.0);
    assert!(!rt.state.poll);
    rt.pointer_down(30.0, 20.0);
    rt.pointer_up(30.0, 20.0);
    rt.frame(5.0 / 60.0);
    assert!(!rt.state.view && !rt.state.press);
}

fn rearmed_every_poll(keyed: bool) -> Runtime<(bool, usize)> {
    fn view(_: &(bool, usize), _: &mut Cx<(bool, usize)>) -> El { el() }
    fn poll(s: &mut (bool, usize), clock: f64, tx: &mut Tx) -> bool {
        s.1 += 1;
        let due = clock + 0.25 + s.1 as f64 * 1e-3;
        if s.0 { tx.wake_at_for("save", due) } else { tx.wake_at(due) }
        false
    }
    let mut rt = Runtime::new((keyed, 0), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    for _ in 0..10 { rt.frame(0.03); }
    rt
}

#[test]
fn a_keyed_timer_rearmed_on_every_poll_leaves_only_its_latest_deadline() {
    let rt = rearmed_every_poll(true);
    let latest = rt.clock() + 0.25 + rt.state.1 as f64 * 1e-3;
    assert_eq!(rt.frame.wake_deadlines().len(), 1, "{:?}", rt.frame.wake_deadlines());
    assert!((rt.frame.wake_deadlines()[0] - latest).abs() < 1e-9, "{:?}", rt.frame.wake_deadlines());
    let rt = rearmed_every_poll(false);
    assert!(rt.frame.wake_deadlines().len() > 5, "unkeyed wakes stack: {:?}", rt.frame.wake_deadlines());
}

#[test]
fn a_poll_asking_wake_after_for_on_every_run_keeps_one_chain() {
    fn poll(s: &mut (usize, f64), _: f64, tx: &mut Tx) -> bool {
        s.0 += 1;
        tx.wake_after_for("tick", std::time::Duration::from_millis(250));
        false
    }
    let rt = busy_then_idle(poll);
    assert!(rt.state.0 <= 21, "four polls a second: {} polls", rt.state.0);
    assert_eq!(rt.frame.app_wake_count(), 1);
    assert!(!rt.frame.polls_stacking());
}

#[test]
fn a_keyed_timer_asked_once_when_armed_fires_though_later_polls_ask_nothing() {
    fn view(_: &Vec<f64>, _: &mut Cx<Vec<f64>>) -> El { el() }
    fn poll(seen: &mut Vec<f64>, clock: f64, _: &mut Tx) -> bool {
        seen.push((clock * 1000.0).round() / 1000.0);
        false
    }
    let mut rt = Runtime::new(Vec::new(), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt.update(|_, tx| tx.wake_after_for("hold", std::time::Duration::from_millis(300)));
    rt.update(|_, tx| tx.wake_at_for("blink", 0.45));
    for _ in 0..6 { rt.frame(0.1); }
    assert!(rt.state.contains(&0.3) && rt.state.contains(&0.45), "{:?}", rt.state);
    assert_eq!(rt.wake_deadline(), None);
}

#[test]
fn keys_replace_only_their_own_deadline_and_infinity_cancels_one() {
    fn view(_: &(), _: &mut Cx<()>) -> El { el() }
    let mut rt = Runtime::new((), view, (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| {
        tx.wake_at(0.4);
        tx.wake_at(0.6);
        tx.wake_at_for("a", 0.5);
        tx.wake_after_for("b", std::time::Duration::from_millis(800));
        tx.wake_after_for("a", std::time::Duration::from_millis(700));
    });
    rt.frame(0.0);
    assert_eq!(rt.frame.wake_deadlines(), [0.4, 0.6, 0.7, 0.8]);
    rt.update(|_, tx| tx.wake_at_for("b", f64::INFINITY));
    rt.frame(0.0);
    assert_eq!(rt.frame.wake_deadlines(), [0.4, 0.6, 0.7]);
    rt.frame(1.0);
    assert_eq!(rt.wake_deadline(), None);
    rt.update(|_, tx| tx.wake_at_for("a", 1.5));
    rt.frame(0.0);
    assert_eq!(rt.frame.wake_deadlines(), [1.5], "a fired key arms again");
}
