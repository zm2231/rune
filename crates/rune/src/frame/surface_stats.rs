//! What each window and overlay surface asked for, drew and missed, as totals and per-second
//! rates. A surface that keeps failing to get drawables, or redraws unpaced, hundreds of times
//! a second for more than two seconds is a bug (it spins a core and, on wgpu 30.0.1, leaks a
//! texture id per failed acquisition), so the meter says so once, in release builds too.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use crate::time::Instant;

#[cfg(not(target_arch = "wasm32"))]
use crate::machine::Effects;
#[cfg(not(target_arch = "wasm32"))]
use crate::window::Missed;

/// Counts of one surface's frame work.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SurfaceCounts {
    /// Frames the host set out to draw while shown, once its display link (if running) gave it
    /// the frame.
    pub redraws: u64,
    /// Redraws that waited for nothing: no display tick, vsync, timer or event came first.
    pub unpaced: u64,
    /// Frames presented.
    pub presents: u64,
    /// Acquisitions skipped because the surface was known to be occluded, so wgpu was never asked.
    pub skipped: u64,
    /// `get_current_texture` calls that gave no drawable: occluded.
    pub occluded: u64,
    /// ...timed out, or failed some other passing way.
    pub timeouts: u64,
    /// ...outdated or lost, after reconfiguring.
    pub outdated: u64,
    /// Event-loop turns while the surface's host lived.
    pub turns: u64,
    /// Turns a deadline or poll started, rather than an event.
    pub wakes: u64,
    /// Successful `wgpu::Surface::configure` calls on this surface.
    pub configures: u64,
    /// Turns an input event (pointer, key, scroll, touch, gesture, IME, file drag) started.
    pub input_turns: u64,
    /// Turns the window's own redraw request started.
    pub redraw_turns: u64,
    /// Turns another window event started: a move, resize, focus, occlusion, scale or theme change.
    pub window_turns: u64,
    /// Turns a display tick started.
    pub tick_turns: u64,
    /// Turns another of Rune's wakes started: an app or live-value update, a window request.
    pub wake_turns: u64,
    /// Turns a raw device event (mouse motion) started.
    pub device_turns: u64,
    /// Turns that brought this surface nothing: the OS woke the loop for a source it handles
    /// itself, such as a Core Animation commit, a system timer or a Mach message.
    pub empty_turns: u64,
    /// Deadline turns whose deadline was still ahead when the loop slept.
    pub timed_wakes: u64,
    /// How late those turns began after their deadline, summed, in microseconds: the OS's
    /// timer slack, or a loop held up by other work.
    pub timed_late_us: u64,
}

impl SurfaceCounts {
    /// Every `get_current_texture` call that gave no drawable.
    pub fn failed(&self) -> u64 { self.occluded + self.timeouts + self.outdated }

    #[cfg(not(target_arch = "wasm32"))]
    fn since(&self, earlier: &SurfaceCounts) -> SurfaceCounts {
        SurfaceCounts {
            redraws: self.redraws - earlier.redraws,
            unpaced: self.unpaced - earlier.unpaced,
            presents: self.presents - earlier.presents,
            skipped: self.skipped - earlier.skipped,
            occluded: self.occluded - earlier.occluded,
            timeouts: self.timeouts - earlier.timeouts,
            outdated: self.outdated - earlier.outdated,
            turns: self.turns - earlier.turns,
            wakes: self.wakes - earlier.wakes,
            configures: self.configures - earlier.configures,
            input_turns: self.input_turns - earlier.input_turns,
            redraw_turns: self.redraw_turns - earlier.redraw_turns,
            window_turns: self.window_turns - earlier.window_turns,
            tick_turns: self.tick_turns - earlier.tick_turns,
            wake_turns: self.wake_turns - earlier.wake_turns,
            device_turns: self.device_turns - earlier.device_turns,
            empty_turns: self.empty_turns - earlier.empty_turns,
            timed_wakes: self.timed_wakes - earlier.timed_wakes,
            timed_late_us: self.timed_late_us - earlier.timed_late_us,
        }
    }

    /// Per second over `secs`, rounded.
    #[cfg(not(target_arch = "wasm32"))]
    fn per(&self, secs: f64) -> SurfaceCounts {
        let r = |n: u64| (n as f64 / secs).round() as u64;
        SurfaceCounts {
            redraws: r(self.redraws), unpaced: r(self.unpaced), presents: r(self.presents), skipped: r(self.skipped),
            occluded: r(self.occluded), timeouts: r(self.timeouts), outdated: r(self.outdated), turns: r(self.turns), wakes: r(self.wakes),
            configures: r(self.configures),
            input_turns: r(self.input_turns), redraw_turns: r(self.redraw_turns), window_turns: r(self.window_turns), tick_turns: r(self.tick_turns),
            wake_turns: r(self.wake_turns), device_turns: r(self.device_turns), empty_turns: r(self.empty_turns),
            timed_wakes: r(self.timed_wakes), timed_late_us: r(self.timed_late_us),
        }
    }
}

/// What paces a surface's frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Pacing {
    /// Not drawing: idle, hidden or occluded.
    #[default]
    Idle,
    /// A running display link: the window's on macOS, the host's for an embedded or iOS view.
    DisplayLink,
    /// Moving without vsync or a display link: a frame-interval timer paces it on macOS when no
    /// display link is running, or the surface opted out via `App::vsync(false)` on Windows/Linux.
    Unpaced,
    /// The present queue paces it (platforms without a display link).
    Vsync,
    /// The display link couldn't be made (every display asleep, say); CoreVideo's status.
    Failed(i32),
}

impl std::fmt::Display for Pacing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Pacing::Idle => f.write_str("idle"),
            Pacing::DisplayLink => f.write_str("display link"),
            Pacing::Unpaced => f.write_str("unpaced"),
            Pacing::Vsync => f.write_str("vsync"),
            Pacing::Failed(status) => write!(f, "display link failed ({status})"),
        }
    }
}

/// One surface's frame counts: `WindowHandle::surface_stats`, `OverlayHandle::surface_stats`
/// and `Runtime::surface_stats`. Totals and pacing are current; rates roll over once a second.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SurfaceStats {
    /// The window's key, or the overlay's name.
    pub name: String,
    pub totals: SurfaceCounts,
    /// Over the last second the surface was busy; zero once it has rested two seconds.
    pub per_second: SurfaceCounts,
    pub pacing: Pacing,
    published: Option<Instant>,
}

impl SurfaceStats {
    /// Rates older than two seconds describe a surface that has since gone quiet.
    fn aged(mut self, now: Instant) -> Self {
        if self.published.is_none_or(|at| now.saturating_duration_since(at) > STALE) { self.per_second = SurfaceCounts::default(); }
        self
    }

    /// One line: `main: 120 presents/s, 0 failed/s (...), pacing: display link`.
    pub fn summary(&self) -> String {
        let (t, r) = (&self.totals, &self.per_second);
        format!(
            "{}: {} redraws/s ({} unpaced), {} presents/s, {} failed acquires/s (occluded {}, timeout {}, outdated {}), {} skipped/s, {} loop turns/s ({} wakes); totals {} presents, {} failed, {} skipped, {} configures; pacing: {}",
            self.name, r.redraws, r.unpaced, r.presents, r.failed(), r.occluded, r.timeouts, r.outdated, r.skipped, r.turns, r.wakes,
            t.presents, t.failed(), t.skipped, t.configures, self.pacing,
        )
    }
}

/// A surface with more failed acquisitions or unpaced redraws a second than this is spinning:
/// above any display's refresh rate.
#[cfg(not(target_arch = "wasm32"))]
const SPIN_RATE: u64 = 400;
/// Seconds in a row over `SPIN_RATE` before the meter says so.
#[cfg(not(target_arch = "wasm32"))]
const SPIN_SECONDS: u32 = 2;
#[cfg(not(target_arch = "wasm32"))]
const WINDOW: Duration = Duration::from_secs(1);
const STALE: Duration = Duration::from_secs(2);

/// Counts one surface's frames, rolls them into per-second rates and publishes them.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct SurfaceMeter {
    totals: SurfaceCounts,
    /// `totals` when the current one-second window began.
    base: SurfaceCounts,
    started: Instant,
    pacing: Pacing,
    /// A timer or event came since the last redraw.
    waited: bool,
    turn: Turn,
    spin: Spin,
    shared: Arc<Mutex<SurfaceStats>>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Ended,
    Unclaimed,
    Claimed,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug)]
enum TurnEvent {
    Began { woke: bool },
    Saw(TurnCause),
    Ended,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TurnCount {
    Cause(TurnCause),
    Empty,
}

#[cfg(not(target_arch = "wasm32"))]
fn step_turn(turn: &mut Turn, event: TurnEvent) -> Effects<TurnCount> {
    let unclaimed = *turn == Turn::Unclaimed;
    match event {
        TurnEvent::Began { woke } => *turn = if woke { Turn::Claimed } else { Turn::Unclaimed },
        TurnEvent::Saw(cause) if unclaimed => {
            *turn = Turn::Claimed;
            return Effects::one(TurnCount::Cause(cause));
        }
        TurnEvent::Saw(_) => return Effects::none(),
        TurnEvent::Ended => *turn = Turn::Ended,
    }
    if unclaimed { Effects::one(TurnCount::Empty) } else { Effects::none() }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TurnCause {
    Input,
    Redraw,
    Window,
    Tick,
    Wake,
    Device,
}

#[cfg(not(target_arch = "wasm32"))]
impl TurnCause {
    pub(crate) fn of_window_event(event: &winit::event::WindowEvent) -> TurnCause {
        use winit::event::WindowEvent as W;
        match event {
            W::RedrawRequested => TurnCause::Redraw,
            W::KeyboardInput { .. } | W::ModifiersChanged(_) | W::Ime(_) | W::CursorMoved { .. } | W::CursorEntered { .. }
            | W::CursorLeft { .. } | W::MouseWheel { .. } | W::MouseInput { .. } | W::PinchGesture { .. } | W::PanGesture { .. }
            | W::DoubleTapGesture { .. } | W::RotationGesture { .. } | W::TouchpadPressure { .. } | W::AxisMotion { .. }
            | W::Touch(_) | W::DroppedFile(_) | W::HoveredFile(_) | W::HoveredFileCancelled => TurnCause::Input,
            _ => TurnCause::Window,
        }
    }

    pub(crate) fn of_wake(event: &crate::window::WakeEvent) -> TurnCause {
        if matches!(event, crate::window::WakeEvent::DisplayTick(_)) { TurnCause::Tick } else { TurnCause::Wake }
    }
}

/// Whether the surface is spinning, by whole one-second windows.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spin {
    /// The last window was under `SPIN_RATE`, or none has rolled.
    Calm,
    /// `seconds` windows in a row over `SPIN_RATE`, fewer than `SPIN_SECONDS`.
    Hot { seconds: u32 },
    /// The meter said so; it never says so again.
    Warned,
}

/// A one-second window rolled over, `spinning` when its rates were over `SPIN_RATE`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug)]
struct Rolled {
    spinning: bool,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpinEffect {
    /// Say the surface has spun for `seconds`.
    Warn { seconds: u32 },
}

#[cfg(not(target_arch = "wasm32"))]
fn step(spin: &mut Spin, event: Rolled) -> Effects<SpinEffect> {
    let seconds = match *spin {
        Spin::Warned => return Effects::none(),
        Spin::Calm => 0,
        Spin::Hot { seconds } => seconds,
    };
    // A long quiet window averages low, which also ends a hot streak.
    let seconds = if event.spinning { seconds + 1 } else { 0 };
    if seconds >= SPIN_SECONDS {
        *spin = Spin::Warned;
        return Effects::one(SpinEffect::Warn { seconds });
    }
    *spin = if seconds == 0 { Spin::Calm } else { Spin::Hot { seconds } };
    Effects::none()
}

#[cfg(not(target_arch = "wasm32"))]
impl SurfaceMeter {
    pub(crate) fn new(name: &str, shared: Arc<Mutex<SurfaceStats>>) -> Self {
        crate::sync::lock_unpoisoned(&shared).name = name.to_owned();
        Self {
            totals: SurfaceCounts::default(), base: SurfaceCounts::default(), started: crate::time::now(), pacing: Pacing::Idle,
            waited: false, turn: Turn::Ended, spin: Spin::Calm, shared,
        }
    }

    pub(crate) fn shared(&self) -> Arc<Mutex<SurfaceStats>> { self.shared.clone() }
    #[cfg(any(test, target_os = "macos"))]
    pub(crate) fn totals(&self) -> SurfaceCounts { self.totals }

    /// A redraw. `paced` when a display tick or vsync paces it; otherwise it's unpaced unless
    /// a timer or event (`waited`) came since the last one.
    pub(crate) fn redraw(&mut self, paced: bool) {
        self.totals.redraws += 1;
        if !paced && !self.waited { self.totals.unpaced += 1; }
        self.waited = false;
        self.tick(crate::time::now());
    }

    /// An event the surface's host handled, which may ask for the next redraw.
    pub(crate) fn waited(&mut self) { self.waited = true; }

    pub(crate) fn presented(&mut self) {
        self.totals.presents += 1;
        self.tick(crate::time::now());
    }

    /// Records a successful `wgpu::Surface::configure` call on this surface.
    pub(crate) fn configured(&mut self) {
        self.totals.configures += 1;
        self.tick(crate::time::now());
    }

    pub(crate) fn skipped(&mut self) {
        self.totals.skipped += 1;
        self.tick(crate::time::now());
    }

    pub(crate) fn failed(&mut self, missed: Missed) {
        match missed {
            Missed::Occluded => self.totals.occluded += 1,
            Missed::Timeout => self.totals.timeouts += 1,
            #[cfg(not(target_arch = "wasm32"))]
            Missed::Outdated => self.totals.outdated += 1,
            Missed::Unconfigured => self.totals.outdated += 1,
        }
        self.tick(crate::time::now());
    }

    /// An event-loop turn, `woke` by a deadline or poll rather than an event. A deadline that
    /// was still ahead when the loop slept paces the redraw it asks for; `late` is how long
    /// after it the turn began.
    pub(crate) fn turn(&mut self, woke: bool, late: Option<Duration>) {
        self.step_turn(TurnEvent::Began { woke });
        self.totals.turns += 1;
        if woke { self.totals.wakes += 1; }
        if let Some(late) = late {
            self.waited = true;
            self.totals.timed_wakes += 1;
            self.totals.timed_late_us += u64::try_from(late.as_micros()).unwrap_or(u64::MAX);
        }
        self.tick(crate::time::now());
    }

    pub(crate) fn saw(&mut self, cause: TurnCause) { self.step_turn(TurnEvent::Saw(cause)); }

    pub(crate) fn end_turn(&mut self) { self.step_turn(TurnEvent::Ended); }

    fn step_turn(&mut self, event: TurnEvent) {
        let t = &mut self.totals;
        for count in step_turn(&mut self.turn, event) {
            *match count {
                TurnCount::Cause(TurnCause::Input) => &mut t.input_turns,
                TurnCount::Cause(TurnCause::Redraw) => &mut t.redraw_turns,
                TurnCount::Cause(TurnCause::Window) => &mut t.window_turns,
                TurnCount::Cause(TurnCause::Tick) => &mut t.tick_turns,
                TurnCount::Cause(TurnCause::Wake) => &mut t.wake_turns,
                TurnCount::Cause(TurnCause::Device) => &mut t.device_turns,
                TurnCount::Empty => &mut t.empty_turns,
            } += 1;
        }
    }

    pub(crate) fn set_pacing(&mut self, pacing: Pacing) {
        self.pacing = pacing;
        crate::sync::lock_unpoisoned(&self.shared).pacing = pacing;
    }

    /// Publishes the totals, and rolls the rates over once a second has passed; the spin
    /// warning, if this roll is it.
    fn tick(&mut self, now: Instant) -> Option<String> {
        let elapsed = now.saturating_duration_since(self.started);
        let (summary, effects) = {
            let mut stats = crate::sync::lock_unpoisoned(&self.shared);
            stats.totals = self.totals;
            if elapsed < WINDOW { return None; }
            stats.per_second = self.totals.since(&self.base).per(elapsed.as_secs_f64());
            stats.published = Some(now);
            let rates = stats.per_second;
            let effects = step(&mut self.spin, Rolled { spinning: rates.failed() > SPIN_RATE || rates.unpaced > SPIN_RATE });
            (stats.summary(), effects)
        };
        self.base = self.totals;
        self.started = now;
        let mut warned = None;
        for effect in effects {
            let SpinEffect::Warn { seconds } = effect;
            let warning = format!("rune: surface has spun for {seconds} s, a bug in Rune: {summary}");
            eprintln!("{warning}");
            warned = Some(warning);
        }
        warned
    }
}

/// How late the loop turned after a deadline that was still ahead when it slept, at `now`;
/// `None` for any other turn: an overdue deadline turns it at once, as a poll does.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn slept(cause: winit::event::StartCause, now: Instant) -> Option<Duration> {
    match cause {
        winit::event::StartCause::ResumeTimeReached { start, requested_resume } if requested_resume > start => {
            Some(now.saturating_duration_since(requested_resume))
        }
        _ => None,
    }
}

/// The published stats, with rates zeroed once they are stale.
pub(crate) fn read(shared: &Mutex<SurfaceStats>) -> SurfaceStats {
    crate::sync::lock_unpoisoned(shared).clone().aged(crate::time::now())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "surface_stats_tests.rs"]
mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "surface_stats_walk_tests.rs"]
mod walk_tests;
