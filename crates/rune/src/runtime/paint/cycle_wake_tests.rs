use super::*;
use crate::el::{El, col, el, icon};

static ARC: crate::Icon = crate::Icon {
    name: "cycle-wake-test-arc",
    view: 16.0,
    body: r#"<path d="M8 2A6 6 0 0 1 13.258 10.89" stroke="currentColor" stroke-width="2" stroke-linecap="round" fill="none"/>"#,
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Spinner {
    #[default]
    Arc,
    Dots,
    DotsScrolledApart,
}

#[derive(Default)]
struct Spin {
    spinner: Spinner,
    polls: usize,
    next: f64,
}

struct PacedHost {
    rt: Runtime<Spin>,
    clock: crate::frame::clock::FrameClock,
    start: crate::time::Instant,
    frames: u32,
}

impl PacedHost {
    fn new(spinner: Spinner, poll: Option<fn(&mut Spin, f64, &mut crate::Tx) -> bool>) -> PacedHost {
        fn loader(spin: &Spin, _: &mut Cx<Spin>) -> El {
            let stops: &'static [(f32, f32)] = &[(0.0, 0.2), (0.5, 1.0), (1.0, 0.2)];
            let dot = |k: usize| el().key(format!("dot{k}")).size(4.0, 4.0).fill(Color::WHITE).a11y_hidden()
                .cycle(rune_motion::Cycle { period: 1.8, phase: k as f32 / 3.0, stops, still: 0.5, fps: 60.0 });
            match spin.spinner {
                Spinner::Arc => el().size(40.0, 40.0)
                    .child(icon(&ARC, 16.0).key("arc").looping(rune_motion::LoopSpec::rotation(0.9).fps(60.0))),
                Spinner::Dots => el().size(40.0, 40.0).child(dot(0)).child(dot(1)).child(dot(2)),
                Spinner::DotsScrolledApart => col().size(40.0, 40.0).scroll(crate::ScrollSpec { stick_bottom: false })
                    .child(el().size(40.0, 10.0).child(dot(0)))
                    .child(el().size(40.0, 400.0))
                    .child(el().size(40.0, 10.0).child(dot(1))),
            }
        }
        let start = crate::time::now();
        let mut rt = Runtime::new(Spin { spinner, ..Spin::default() }, loader, (40.0, 40.0), Env::new(true, 2.0));
        rt.wall_start = Some(start);
        rt.frame.set_test_clock(crate::ManualClock::new(120.0));
        rt.poll = poll;
        let mut host = PacedHost { rt, clock: crate::frame::clock::FrameClock::new(start), start, frames: 0 };
        host.frame();
        host
    }

    fn next(&mut self) -> crate::time::Instant {
        self.frames += 1;
        let secs = f64::from(self.frames) / 60.0 + 0.0013;
        self.rt.frame.test_clock_mut().unwrap().seek(secs);
        self.start + std::time::Duration::from_secs_f64(secs)
    }

    fn frame(&mut self) -> bool {
        let at = self.next();
        let (core, mut app) = self.rt.split_mut();
        self.clock.advance_core(core, &mut app, at, false).0
    }

    fn step(&mut self) -> Result<Vec<u32>, &'static str> {
        let at = self.next();
        let dt = at.saturating_duration_since(self.clock.last()).as_secs_f64();
        let patched = self.rt.core_mut().loop_step(dt)?;
        self.clock.frame_step(at, true);
        self.rt.frame.set_frame_target(at);
        Ok(patched)
    }

    fn turn(&self) -> f32 {
        self.rt.instances.iter().find(|q| q.params[1] == crate::render::KIND_GLYPH).expect("the arc is drawn").params[0]
    }
}

#[test]
fn paced_rotation_keeps_its_speed_on_a_resting_window_and_steps_at_its_wake() {
    let (mut framed, mut stepped) = (PacedHost::new(Spinner::Arc, None), PacedHost::new(Spinner::Arc, None));
    for host in [&mut framed, &mut stepped] {
        for _ in 0..6 {
            assert!(!host.frame(), "a paced rotation asks for no display-rate frames");
            let due = host.rt.wake_deadline().expect("it wakes for its next step");
            assert!(due - host.rt.clock <= 1.0 / 60.0 + 1e-9, "next step {} s away", due - host.rt.clock);
        }
    }
    let before = framed.turn();
    framed.frame();
    let turned = (framed.turn() - before).rem_euclid(std::f32::consts::TAU);
    let full = std::f32::consts::TAU / 0.9 / 60.0;
    assert!((turned - full).abs() < 1e-3, "a frame of a resting window turns it {turned}, a 60th of a second turns it {full}");

    let patched = stepped.step().expect("its wake, reached frame by frame, takes a loop-only step");
    assert_eq!(patched.len(), 1);
    let (step, frame) = (stepped.turn(), framed.turn());
    assert!((step - frame).abs() < 1e-4, "step turned to {step}, a frame to {frame}");
    assert!(stepped.rt.wake_deadline().is_some_and(|next| next > stepped.rt.clock), "the step armed the next wake");
}

#[test]
fn paced_spinners_beside_an_idle_poll_run_the_poll_only_at_its_own_wakes() {
    fn poll(spin: &mut Spin, clock: f64, tx: &mut crate::Tx) -> bool {
        spin.polls += 1;
        while spin.next <= clock {
            spin.next += 0.25;
        }
        tx.wake_at(spin.next);
        false
    }
    let full = std::f32::consts::TAU / 0.9 / 60.0;
    for spinner in [Spinner::Arc, Spinner::Dots] {
        let dots = spinner == Spinner::Dots;
        let mut host = PacedHost::new(spinner, Some(poll));
        host.rt.state.polls = 0;
        let (mut steps, mut refused) = (0, Vec::new());
        for _ in 0..120 {
            let before = (!dots).then(|| host.turn());
            match host.step() {
                Ok(_) => {
                    steps += 1;
                    if let Some(before) = before {
                        let turned = (host.turn() - before).rem_euclid(std::f32::consts::TAU);
                        assert!((turned - full).abs() < 1e-3, "a step turned it {turned}, a 60th of a second turns it {full}");
                    }
                }
                Err(why) => {
                    refused.push(why);
                    host.frames -= 1;
                    host.frame();
                }
            }
        }
        let (polls, what) = (host.rt.state.polls, if dots { "dots" } else { "a turning arc" });
        assert!(polls <= 9, "two seconds of {what} at 60 fps ran the app's 4-a-second poll {polls} times; refusals: {refused:?}");
        assert!(steps >= 110, "{what}: {steps} of 120 frames were loop-only; refusals: {refused:?}");
    }
}

#[test]
fn a_spinner_scrolled_out_of_sight_leaves_the_one_in_sight_stepping() {
    let (mut framed, mut stepped) = (PacedHost::new(Spinner::DotsScrolledApart, None), PacedHost::new(Spinner::DotsScrolledApart, None));
    for host in [&mut framed, &mut stepped] {
        for _ in 0..3 {
            host.frame();
        }
    }
    framed.frame();
    let patched = stepped.step().unwrap_or_else(|why| panic!("the dot in sight takes a loop-only step, refused: {why}"));
    assert_eq!(patched.len(), 1);
    assert_eq!(bytemuck::cast_slice::<_, u8>(&stepped.rt.instances), bytemuck::cast_slice::<_, u8>(&framed.rt.instances), "the step draws what a frame would");
}
