//! Keeps a window off screen until its first frame lands. Windows shows a window before
//! anything presents into it, and DWM fills that empty client area white for a frame or more
//! (Hex #850). Cloaked, the window takes paints and presents, but nothing of it reaches the
//! screen. As OpenCode Desktop's windows stay hidden until their content is ready, or a timeout
//! shows them anyway (`packages/desktop/src/main/windows/reveal-machine.ts`).
//!
//! When the window comes on screen is `window::cloak`'s state machine. This side makes its
//! effects: DWM's cloak, the background painting of a window that shows before its frame
//! (`bare`), and the focus; it asks the GPU whether a presented frame is finished, and the swap
//! chain whether the compositor took it, without waiting for either, as the device may be busy
//! with other windows' work.
//!
//! A window that should take the focus doesn't take it as it shows: activating it starts the
//! thread's text services (TSF), about 7,500 µs on the UI thread, and that would come before the
//! frame. It shows without activating and activates as the cloak lifts, once its frame is up.

#![allow(unsafe_code)]

mod bare;
pub(crate) mod trace;

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};

use crate::window::cloak::{CloakEffect, CloakEvent, CloakState, counted};

/// Run when the GPU finishes a frame the cloak asked about (`Cloak::presented`), on whichever
/// thread polls the device.
pub(crate) struct Finish {
    frame: Option<(u32, Arc<AtomicU32>)>,
    stamp: Option<(trace::Stamp, &'static str)>,
}

impl Finish {
    pub(crate) fn signal(self) {
        if let Some((frame, finished)) = &self.frame { finished.store(*frame, Ordering::Release); }
        if let Some((stamp, what)) = self.stamp { stamp.line(what); }
    }
}

/// A window's cloak.
#[derive(Default)]
pub(crate) struct Cloak {
    state: Cell<CloakState>,
    /// The last GPU frame asked about, and the last the GPU finished (`Finish`).
    frames: Cell<u32>,
    finished: Arc<AtomicU32>,
    trace: trace::Trace,
}

impl Cloak {
    /// Cloaks the window until `lift`, or `until` at the latest; with `activate` it takes
    /// the focus as the cloak lifts.
    pub(crate) fn hold(&self, window: &winit::window::Window, until: Instant, activate: bool) {
        if self.state.get() == CloakState::Lifted { self.trace.show(id(window), until); }
        self.apply(window, CloakEvent::Hold { until, activate });
    }

    /// Whether the window still waits for its first frame, cloaked or bare: `lift` is owed.
    pub(crate) fn held(&self) -> bool { self.state.get() != CloakState::Lifted }

    /// Whether `presented` logs the swap chain's count for the frame just presented.
    pub(crate) fn traces(&self) -> bool { trace::on() }

    /// A GPU frame was presented at `now`, `present` its swap chain count, as logged. A held window waits
    /// for the GPU to finish it: the caller runs the returned `Finish` then
    /// (`Queue::on_submitted_work_done`), and `lift_if_due` asks. A bare window stops painting
    /// its background.
    pub(crate) fn presented(&self, window: &winit::window::Window, now: Instant, present: Option<u32>) -> Option<Finish> {
        let hwnd = id(window);
        let state = self.state.get();
        let frame = matches!(state, CloakState::Held { .. }).then(|| {
            let frame = self.frames.get().wrapping_add(1);
            self.frames.set(frame);
            frame
        });
        let stamp = self.trace.present(hwnd, state != CloakState::Lifted, frame, present);
        if let Some(frame) = frame {
            self.apply(window, CloakEvent::Presented { now, frame });
        } else if matches!(state, CloakState::Bare { .. }) {
            self.apply(window, CloakEvent::Presented { now, frame: 0 });
        }
        let what = if frame.is_some() { "gpu finished the cloaked frame" } else { "gpu finished that present" };
        (frame.is_some() || stamp.is_some()).then(|| Finish {
            frame: frame.map(|f| (f, self.finished.clone())),
            stamp: stamp.map(|s| (s, what)),
        })
    }

    /// Moves a held cloak's deadline, as when making the GPU took part of it.
    pub(crate) fn extend(&self, window: &winit::window::Window, until: Instant) {
        self.trace.step(id(window), "its GPU is made");
        self.state.set(self.state.get().step(CloakEvent::Extend { until }).0);
    }

    /// When the cloak next asks the GPU or the compositor about its frame, or gives up on it.
    pub(crate) fn deadline(&self) -> Option<Instant> { self.state.get().deadline() }

    /// Its frame landed: uncloaks, or stops painting the background of a window shown bare.
    pub(crate) fn lift(&self, window: &winit::window::Window) { self.apply(window, CloakEvent::Lift); }

    /// The compositor took the window's last presented frame (`window::room`): a window waiting
    /// on that frame comes on screen. True when its next frame must be drawn whole
    /// (`lift_if_due`).
    pub(crate) fn taken(&self, window: &winit::window::Window) -> bool {
        if !matches!(self.state.get(), CloakState::Rendering { .. } | CloakState::Landing { .. }) { return false; }
        self.trace.taken(id(window));
        self.apply(window, CloakEvent::Taken)
    }

    /// Uncloaks a window that hid, without activating it.
    pub(crate) fn hidden(&self, window: &winit::window::Window) { self.apply(window, CloakEvent::Hidden); }

    /// Whether `lift_if_due` at `now` paints the window's background: its deadline passed, or it
    /// is bare.
    pub(crate) fn paints_at(&self, now: Instant) -> bool { self.state.get().paints_at(now) }

    /// When a check or the deadline is due at `now`: asks whether the compositor took the
    /// presented frame (`taken`, which polls the swap chain's object), then whether the GPU
    /// finished it (`poll_gpu` drives the device's callbacks without waiting). A finished frame
    /// the compositor doesn't take within `LANDING` shows anyway. Past the deadline with no
    /// finished frame it shows the window painted with its opaque `background` (8-bit sRGB)
    /// rather than the white DWM shows a window that drew nothing, and keeps it painted (exposed
    /// areas, a changed background) until a frame lands; a transparent window (no `background`)
    /// shows as it is.
    ///
    /// True when a GPU window came on screen this way: whatever it presented while cloaked, its
    /// next frame must be drawn and presented whole, as the compositor may not show the cloaked
    /// one.
    pub(crate) fn lift_if_due(
        &self,
        window: &winit::window::Window,
        now: Instant,
        background: impl FnOnce() -> Option<[u8; 3]>,
        poll_gpu: impl FnOnce(),
        taken: impl FnOnce() -> bool,
    ) -> bool {
        if !self.state.get().due(now) { return false; }
        if matches!(self.state.get(), CloakState::Rendering { .. } | CloakState::Landing { .. }) && taken() {
            return self.taken(window);
        }
        if let CloakState::Rendering { frame, .. } = self.state.get() {
            poll_gpu();
            if counted(self.finished.load(Ordering::Acquire), frame) {
                self.trace.step(id(window), "gpu finished, seen by the cloak");
                crate::marks::mark("window.shown");
                self.apply(window, CloakEvent::Finished { now, frame });
            }
        }
        self.apply(window, CloakEvent::Tick { now, background: background() })
    }

    fn apply(&self, window: &winit::window::Window, event: CloakEvent) -> bool {
        let (next, effect) = self.state.get().step(event);
        self.state.set(next);
        self.trace.effect(id(window), effect);
        match effect {
            CloakEffect::None => {}
            // A window DWM won't cloak shows as it is: nothing is held, and it activates now.
            CloakEffect::Cloak => {
                if !set(window, true) {
                    self.state.set(CloakState::Lifted);
                    if matches!(next, CloakState::Held { activate: true, .. }) { activate(window); }
                }
            }
            CloakEffect::Uncloak { activate: then, .. } => {
                set(window, false);
                crate::marks::mark("window.uncloaked");
                if then { activate(window); }
            }
            CloakEffect::ShowBare { activate: then, background } => {
                bare::paint(window, background);
                set(window, false);
                crate::marks::mark("window.uncloaked.bare");
                if then { activate(window); }
            }
            CloakEffect::Repaint { background } => bare::paint(window, background),
            CloakEffect::Clothe => bare::stop(window),
        }
        effect.shows_gpu_window()
    }
}

fn id(window: &winit::window::Window) -> usize { super::hwnd(window).map_or(0, |h| h as usize) }

fn set(window: &winit::window::Window, cloaked: bool) -> bool {
    let Some(hwnd) = super::hwnd(window) else { return false };
    let value = i32::from(cloaked);
    // SAFETY: DWMWA_CLOAK reads one BOOL from `value` for a window this thread owns.
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&raw const value).cast(), 4) >= 0 }
}

/// Brings the window to the foreground and gives it the focus, as a show that activates would,
/// when this process may take the foreground (a launch by the user). Otherwise it stays where a
/// show without the foreground puts it, below the foreground window: a `SetForegroundWindow` that
/// Windows refuses also holds the window under the foreground window from then on, so another
/// process's `HWND_TOPMOST` (PowerToys' Always On Top) succeeds and changes nothing.
/// `AllowSetForegroundWindow` for this process fails exactly when this process can't take it.
/// The launch's first window doesn't take the foreground when whoever started the process asked
/// for a show without activation (`STARTUPINFO`'s `SW_SHOWNOACTIVATE`, `SW_SHOWNA`, a minimized
/// show), as Windows applies that to a first `ShowWindow`: a script or a test that starts the app
/// in the background keeps the user's window in front.
fn activate(window: &winit::window::Window) {
    let Some(hwnd) = super::hwnd(window) else { return };
    if launch_asks_no_activation() || !take_foreground(hwnd) { return; }
    crate::marks::mark("window.activated");
}

/// Brings `hwnd` to the foreground and gives it the focus when this process may take the
/// foreground, and otherwise leaves it where it is (see `activate`). False when it may not.
pub(super) fn take_foreground(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    // SAFETY: plain calls on this process's id and a window this thread owns.
    unsafe {
        if windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows_sys::Win32::System::Threading::GetCurrentProcessId()) == 0 { return false; }
        windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
    }
    true
}

/// Whether this is the launch's first activation and the launch asked for none (see `activate`).
fn launch_asks_no_activation() -> bool {
    use windows_sys::Win32::System::Threading::{GetStartupInfoW, STARTF_USESHOWWINDOW, STARTUPINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_MINIMIZE, SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE};
    static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    if !FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) { return false; }
    // SAFETY: GetStartupInfoW fills the struct whose size it's given.
    let info = unsafe {
        let mut info: STARTUPINFOW = std::mem::zeroed();
        info.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        GetStartupInfoW(&mut info);
        info
    };
    info.dwFlags & STARTF_USESHOWWINDOW != 0 && [SW_SHOWNOACTIVATE, SW_SHOWNA, SW_SHOWMINNOACTIVE, SW_MINIMIZE].contains(&i32::from(info.wShowWindow))
}

#[cfg(test)]
#[path = "cloak_tests.rs"]
mod tests;
