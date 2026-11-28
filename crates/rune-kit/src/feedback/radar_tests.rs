use rune::Cycle;

use super::dots;

#[test]
fn every_dot_samples_on_each_display_frame_and_the_sweep_moves_on_them() {
    assert!(dots().iter().all(|d| d.cycle.fps == Cycle::DISPLAY_RATE), "no dot steps on a timer of its own");
    let at = |t: f64| dots().iter().map(|d| d.cycle.sample(t)).collect::<Vec<f32>>();
    let mut last = at(0.0);
    let mut changed = 0;
    // Half a second at 120 Hz. Every spinner samples these same dots at the same wall-clock time,
    // so spinners on screen share one phase.
    for n in 1..=60 {
        let now = at(f64::from(n) / 120.0);
        if now != last {
            changed += 1;
        }
        last = now;
    }
    assert!(changed >= 58, "the sweep moved on {changed} of 60 display frames");
}

#[test]
fn the_reduced_motion_pose_shows_the_sweep() {
    let still: Vec<f32> = dots().iter().map(|d| d.cycle.still).collect();
    assert_eq!(still.len(), 25);
    assert!(still.iter().any(|&a| a > 0.5) && still.iter().any(|&a| a < 0.3), "the held pose shows the sweep: {still:?}");
}
