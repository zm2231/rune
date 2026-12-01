//! How long showing an overlay holds up another window's frames. A window animates every frame;
//! once its app's `poll` sees `OVERLAY_STALL_AT` seconds (default 2) it shows an overlay, and the
//! window's longest and median gap between drawn frames are printed, over every gap that touches
//! the span from 50 ms before the show to two seconds after it, with how long after the window's
//! first drawn frame the show came (or that it came before it) and the longest gap that starts
//! inside the span (a window still finishing its own first frames when the show comes has a gap
//! that starts before it).
//! `OVERLAY_STALL_RESHOW=1` hides the overlay two seconds after its show and shows it again two
//! seconds later, measured the same way. The app quits once every show is measured, or at
//! `OVERLAY_STALL_SECONDS` (by default 30 seconds after the last show is due).
//!
//! On Windows, `RUNE_CLOAK_LOG=1` adds `rune-gpu` lines timing each step of the overlay's GPU
//! setup on the UI thread, and `rune-frame` lines for every window present.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use rune::time::Instant;
use rune::{App, AppHandle, AppSpec, Color, Cx, El, FrameOutcome, OverlayHandle, OverlaySpec, RunOptions, Tx, WindowSpec, el, text};

const FRAME: Duration = Duration::from_millis(8);
const SPAN: f64 = 2.0;

struct State {
    t: f64,
    overlay: Option<OverlayHandle<()>>,
    plan: Vec<(f64, bool)>,
}

struct Gaps {
    frames: Vec<Instant>,
    shows: Vec<Instant>,
    printed: usize,
    expected: usize,
    app: AppHandle<State>,
}

impl Gaps {
    fn frame(&mut self, at: Instant) {
        self.frames.push(at);
        while let Some(&show) = self.shows.get(self.printed) {
            if at.saturating_duration_since(show) < Duration::from_secs_f64(SPAN) { break; }
            self.print(show);
            self.printed += 1;
            if self.printed == self.expected { self.app.quit(); }
        }
    }

    fn print(&self, show: Instant) {
        let from = show.checked_sub(Duration::from_millis(50)).unwrap_or(show);
        let to = show + Duration::from_secs_f64(SPAN);
        let first = self.frames.iter().rposition(|t| *t <= from).unwrap_or(0);
        let last = self.frames.iter().position(|t| *t >= to).unwrap_or(self.frames.len().saturating_sub(1));
        let span = self.frames.get(first..=last).unwrap_or_default();
        let gap = |w: &[Instant]| w[1].saturating_duration_since(w[0]).as_secs_f64() * 1e3;
        let mut gaps: Vec<f64> = span.windows(2).map(gap).collect();
        let worst = gaps.iter().copied().fold(0.0, f64::max);
        let inside = span.windows(2).filter(|w| w[0] >= from).map(gap).fold(0.0, f64::max);
        gaps.sort_by(f64::total_cmp);
        let median = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0);
        let when = match self.frames.first() {
            Some(first) if show >= *first => format!("shown {:.2}s after the window's first drawn frame", show.duration_since(*first).as_secs_f64()),
            _ => "shown before the window's first drawn frame".to_owned(),
        };
        eprintln!(
            "overlay-stall show {}: worst gap {worst:.1}ms, median {median:.1}ms over {} frames; {when}; worst gap starting inside the span {inside:.1}ms",
            self.printed + 1, span.len(),
        );
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let x = 40.0 + 300.0 * (0.5 + 0.5 * (s.t * 3.0).sin() as f32);
    el().w_full().h_full().fill(Color { r: 0.02, g: 0.03, b: 0.04, a: 1.0 })
        .child(el().key("bar").size(40.0, 40.0).radius(8.0).fill(Color { r: 0.2, g: 0.6, b: 1.0, a: 1.0 })
            .pin(Some(x), Some(80.0), None, None))
}

fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    s.t = t;
    while let Some(&(at, show)) = s.plan.first() && t >= at {
        s.plan.remove(0);
        if let Some(overlay) = &s.overlay {
            if show {
                SHOWS.with(|shows| shows.borrow_mut().push(rune::time::now()));
                overlay.show();
            } else {
                overlay.hide();
            }
        }
    }
    tx.wake_after(FRAME);
    true
}

thread_local! {
    static SHOWS: RefCell<Vec<Instant>> = const { RefCell::new(Vec::new()) };
}

fn seconds(name: &str, default: f64) -> f64 {
    rune::env::var(name).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() {
    let at = seconds("OVERLAY_STALL_AT", 2.0);
    let mut plan = vec![(at, true)];
    if rune::env::var("OVERLAY_STALL_RESHOW").is_some_and(|v| v != "0") {
        plan.extend([(at + SPAN, false), (at + 2.0 * SPAN, true)]);
    }
    let last = plan.iter().filter(|(_, show)| *show).map(|(at, _)| *at).fold(0.0, f64::max);
    let expected = plan.iter().filter(|(_, show)| *show).count();
    let quit = seconds("OVERLAY_STALL_SECONDS", last + 30.0);
    rune::run_windows_with(RunOptions { accessory: false }, move |_| {
        let spec = AppSpec { poll: Some(poll), ..AppSpec::new("Overlay stall", (420.0, 200.0), || State { t: 0.0, overlay: None, plan: Vec::new() }, view) };
        let app = App::new(spec);
        let gaps = Rc::new(RefCell::new(Gaps { frames: Vec::new(), shows: Vec::new(), printed: 0, expected, app: app.handle() }));
        let mut app = app.on_frame_encoded(move |f| {
            if f.outcome() != FrameOutcome::Drawn || f.window() != Some("main") { return; }
            let mut gaps = gaps.borrow_mut();
            SHOWS.with(|shows| gaps.shows.clone_from(&shows.borrow()));
            gaps.frame(f.at());
        });
        let overlay = app.overlay(OverlaySpec::new("Overlay stall", (220.0, 60.0), |_: &(), _: &mut Cx<()>| {
            el().padding(12.0).radius(16.0).fill(Color { r: 0.1, g: 0.12, b: 0.16, a: 0.95 }).child(text("overlay").color(Color::WHITE))
        }), ());
        let handle = app.handle();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(quit));
            handle.quit();
        });
        app = app.init(move || State { t: 0.0, overlay: Some(overlay), plan });
        vec![WindowSpec::from_app("main", app)]
    });
}
