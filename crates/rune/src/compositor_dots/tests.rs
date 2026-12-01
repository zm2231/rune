use std::cell::RefCell;

use super::*;

fn linear(times: &[f64], values: &[f64], x: f64) -> f64 {
    let k = times.iter().position(|&t| t >= x).unwrap_or(times.len() - 1);
    if k == 0 { return values[0]; }
    let (x0, x1) = (times[k - 1], times[k]);
    if x1 <= x0 { return values[k]; }
    values[k - 1] + (values[k] - values[k - 1]) * (x - x0) / (x1 - x0)
}

#[test]
fn core_animation_keyframes_sample_as_the_cycle_does() {
    let shapes: [&'static [(f32, f32)]; 4] = [
        &[(0.0, 0.2), (0.4, 1.0), (1.0, 0.2)],
        &[(0.1, 0.9), (0.3, 0.2), (0.62, 0.55)],
        &[(0.0, 0.3), (0.5, 0.3), (0.5, 1.0), (0.8, 0.4)],
        &[(0.25, 0.7)],
    ];
    for stops in shapes {
        let cycle = Cycle { period: 1.8, phase: 0.3, stops, still: 0.5, fps: 60.0 };
        let (times, values) = keyframes(&cycle);
        assert_eq!((times[0], *times.last().unwrap()), (0.0, 1.0), "{stops:?}: keyframes span the whole loop");
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "{stops:?}: key times never go back");
        for k in 0..1000 {
            let x = f64::from(k) / 1000.0;
            let t = (x + f64::from(cycle.phase)) * f64::from(cycle.period);
            let want = f64::from(cycle.sample(t));
            let got = linear(&times, &values, x);
            assert!((got - want).abs() < 1e-4, "{stops:?} at {x}: Core Animation {got}, Rune {want}");
        }
    }
}

#[test]
fn a_dot_is_already_running_at_its_wall_clock_place_when_it_mounts() {
    let epoch = 5000.0;
    for phase in [0.0, 0.25, 0.99, 1.5, -0.3] {
        let cycle = Cycle { period: 1.8, phase, stops: &[(0.0, 0.0), (1.0, 1.0)], still: 0.5, fps: 60.0 };
        let begin = begin_time(epoch, &cycle);
        assert!(begin <= epoch, "phase {phase}: the animation has begun by Rune's clock 0");
        for clock in [0.0, 0.4, 12.3] {
            let local = ((epoch + clock - begin) / f64::from(cycle.period)).rem_euclid(1.0);
            assert!((local - f64::from(cycle.sample(clock))).abs() < 1e-5, "phase {phase} at {clock}");
        }
    }
}

#[test]
fn the_frame_rate_follows_the_dots_capped_by_the_ambient_rate() {
    let dot = |fps| CycleDot { rect: [0.0; 4], radius: 0.0, cycle: Cycle { period: 1.0, phase: 0.0, stops: &[(0.0, 1.0)], still: 1.0, fps } };
    let sixty = [dot(60.0), dot(30.0)];
    assert_eq!(frame_rate(&sixty, None), 60.0);
    assert_eq!(frame_rate(&sixty, Some(30.0)), 30.0);
    assert_eq!(frame_rate(&[dot(Cycle::DISPLAY_RATE)], Some(30.0)), 30.0);
    assert_eq!(frame_rate(&[dot(Cycle::DISPLAY_RATE)], None), 0.0);
}

#[derive(Debug, Clone, PartialEq)]
enum Op {
    Make(u64, f64, f32),
    Place(u64, Placement),
    Paint(u64, Color, f32),
    Remove(u64),
}

#[derive(Default)]
struct Log {
    ops: RefCell<Vec<Op>>,
    next: RefCell<u64>,
}

impl Log {
    fn take(&self) -> Vec<Op> { std::mem::take(&mut self.ops.borrow_mut()) }
}

struct Fake<'l> {
    n: u64,
    log: &'l Log,
}

impl<'l> SpinnerLayers for Fake<'l> {
    type Root = &'l Log;
    fn make(root: &&'l Log, _: &'static [CycleDot], epoch: f64, fps: f32) -> Option<Self> {
        let n = { let mut k = root.next.borrow_mut(); *k += 1; *k };
        root.ops.borrow_mut().push(Op::Make(n, epoch, fps));
        Some(Fake { n, log: root })
    }
    fn place(&self, _: &'static [CycleDot], at: &Placement) { self.log.ops.borrow_mut().push(Op::Place(self.n, *at)); }
    fn paint(&self, color: Color, opacity: f32) { self.log.ops.borrow_mut().push(Op::Paint(self.n, color, opacity)); }
    fn remove(&self) { self.log.ops.borrow_mut().push(Op::Remove(self.n)); }
}

fn dots() -> &'static [CycleDot] {
    static DOTS: [CycleDot; 1] = [CycleDot { rect: [0.25, 0.25, 0.5, 0.5], radius: 0.5, cycle: Cycle { period: 1.0, phase: 0.0, stops: &[(0.0, 0.2), (1.0, 1.0)], still: 0.2, fps: 60.0 } }];
    &DOTS
}

fn draw(id: u64, x: f32) -> DotsDraw {
    DotsDraw { id: NodeId(id), dots: dots(), rect: [x, 20.0, 28.0, 28.0], clip: [x, 20.0, 28.0, 28.0], color: Color::WHITE, opacity: 1.0 }
}

#[test]
fn spinner_layers_are_made_once_moved_when_they_move_and_removed_when_they_go() {
    let log = Log::default();
    let mut spinners: Spinners<Fake<'_>> = Spinners::default();
    let root = &log;
    spinners.sync(&root, &[draw(1, 10.0)], 2.0, || 100.0, None);
    let at = Placement::of(&draw(1, 10.0), 2.0);
    assert_eq!(log.take(), vec![Op::Make(1, 100.0, 60.0), Op::Place(1, at), Op::Paint(1, Color::WHITE, 1.0)]);
    assert_eq!(at, Placement { clip: [5.0, 10.0, 14.0, 14.0], body: [0.0, 0.0, 14.0, 14.0] });
    spinners.sync(&root, &[draw(1, 10.0)], 2.0, || unreachable!(), None);
    assert!(log.take().is_empty(), "an unchanged spinner costs nothing");
    let moved = DotsDraw { color: Color::BLACK, ..draw(1, 30.0) };
    spinners.sync(&root, &[moved, draw(2, 60.0)], 2.0, || unreachable!(), None);
    assert_eq!(log.take(), vec![
        Op::Place(1, Placement::of(&moved, 2.0)), Op::Paint(1, Color::BLACK, 1.0),
        Op::Make(2, 100.0, 60.0), Op::Place(2, Placement::of(&draw(2, 60.0), 2.0)), Op::Paint(2, Color::WHITE, 1.0),
    ], "a second spinner shares the first one's epoch, so they stay in phase");
    spinners.sync(&root, &[draw(2, 60.0)], 2.0, || 100.0, Some(30.0));
    assert_eq!(log.take(), vec![Op::Remove(1), Op::Remove(2), Op::Make(3, 100.0, 30.0), Op::Place(3, Placement::of(&draw(2, 60.0), 2.0)), Op::Paint(3, Color::WHITE, 1.0)],
        "a removed spinner goes; a new frame rate remakes the animation");
    spinners.sync(&root, &[], 2.0, || unreachable!(), Some(30.0));
    assert_eq!(log.take(), vec![Op::Remove(3)]);
    assert!(spinners.idle());
    spinners.sync(&root, &[draw(4, 0.0)], 2.0, || 250.0, None);
    assert_eq!(log.take()[0], Op::Make(4, 250.0, 60.0), "with none left, the next spinner takes a fresh epoch");
}

#[test]
fn a_clipped_spinner_sits_inside_its_clip() {
    let d = DotsDraw { clip: [14.0, 26.0, 20.0, 10.0], ..draw(1, 10.0) };
    let at = Placement::of(&d, 2.0);
    assert_eq!(at.clip, [7.0, 13.0, 10.0, 5.0]);
    assert_eq!(at.body, [-2.0, -3.0, 14.0, 14.0]);
    assert_eq!(at.dot(&dots()[0]), ([3.5, 3.5, 7.0, 7.0], 3.5));
}
