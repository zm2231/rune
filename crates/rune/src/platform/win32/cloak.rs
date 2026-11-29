//! Keeps a window off screen until its first frame lands. Windows shows a window before
//! anything presents into it, and DWM fills that empty client area white for a frame or more
//! (Hex #850). Cloaked, the window takes paints and presents, but nothing of it reaches the
//! screen. As OpenCode Desktop's windows stay hidden until their content is ready, or a timeout
//! shows them anyway (`packages/desktop/src/main/windows/reveal-machine.ts`).
//!
//! A frame presented while cloaked and finished on the GPU isn't on screen yet: uncloaked then,
//! the window shows DWM's white until the compositor takes a frame of it. So the cloak stays
//! until the swap chain's statistics report the frame shown, or `LANDING` at the latest, after
//! which the window shows painted with its background and draws again.
//!
//! A window that should take the focus doesn't take it as it shows: activating it starts the
//! thread's text services (TSF), about 7,500 µs on the UI thread, and that would come before the
//! frame. It shows without activating and activates as the cloak lifts, once its frame is up.

#![allow(unsafe_code)]

mod bare;

use std::cell::Cell;
use std::time::{Duration, Instant};

use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};

/// How long a presented frame may take to reach the screen before the window shows without it.
pub(crate) const LANDING: Duration = Duration::from_millis(100);

/// How often a landing frame's statistics are asked again.
const LANDING_CHECK: Duration = Duration::from_millis(4);

/// Whether DWM keeps the window off screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CloakState {
    /// On screen with a frame (or hidden the ordinary way).
    #[default]
    Lifted,
    /// Cloaked until its frame lands, or `until` at the latest; `activate` when it takes the
    /// focus as it comes on screen.
    Held { until: Instant, activate: bool },
    /// Cloaked with its frame presented and finished on the GPU, until the compositor shows
    /// `present` (the swap chain's count for it, when it keeps one), or `until` at the latest;
    /// `check` is when to ask again.
    Landing { until: Instant, check: Instant, present: Option<u32>, activate: bool },
    /// On screen before its first frame, painted with `background` (8-bit sRGB) until it lands.
    Bare { background: [u8; 3] },
}

pub(crate) enum CloakEvent {
    /// Shown before its frame: cloak until `until` at the latest, then activate it if asked.
    Hold { until: Instant, activate: bool },
    /// Making the GPU took part of the wait: give up at `until` instead.
    Extend { until: Instant },
    /// A frame that covers the window landed (a CPU frame, a handed-over surface).
    Lift,
    /// A GPU frame was presented and finished at `now`; `present` is the swap chain's count.
    Presented { now: Instant, present: Option<u32> },
    /// The compositor shows the landing frame.
    Landed,
    /// It hid: off without taking the focus.
    Hidden,
    /// The loop turned at `now`, with the window's opaque `background` as it is now (none for a
    /// transparent window, which shows as it is).
    Tick { now: Instant, background: Option<[u8; 3]> },
}

/// What a cloak transition asks DWM and the window's painting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloakEffect {
    None,
    Cloak,
    /// Uncloak, and activate the window when the cloak was asked to.
    Uncloak { activate: bool },
    /// Uncloak with no frame: paint `background` wherever the window shows until one lands.
    ShowBare { activate: bool, background: [u8; 3] },
    /// The background changed while bare: paint the new one.
    Repaint { background: [u8; 3] },
    /// The first frame landed on a bare window, or it hid: stop painting the background.
    Clothe,
}

impl CloakState {
    pub(crate) fn step(self, event: CloakEvent) -> (CloakState, CloakEffect) {
        match (self, event) {
            (CloakState::Lifted, CloakEvent::Hold { until, activate }) => (CloakState::Held { until, activate }, CloakEffect::Cloak),
            (CloakState::Held { activate: was, .. }, CloakEvent::Hold { until, activate }) => (CloakState::Held { until, activate: was || activate }, CloakEffect::None),
            (CloakState::Held { activate, .. }, CloakEvent::Extend { until }) => (CloakState::Held { until, activate }, CloakEffect::None),
            (CloakState::Held { activate, .. }, CloakEvent::Lift) => (CloakState::Lifted, CloakEffect::Uncloak { activate }),
            (CloakState::Held { activate, .. }, CloakEvent::Presented { now, present }) => (CloakState::Landing { until: now + LANDING, check: now + LANDING_CHECK, present, activate }, CloakEffect::None),
            (CloakState::Landing { until, check, present, activate: was }, CloakEvent::Hold { activate, .. }) => (CloakState::Landing { until, check, present, activate: was || activate }, CloakEffect::None),
            (CloakState::Landing { activate, .. }, CloakEvent::Lift | CloakEvent::Landed) => (CloakState::Lifted, CloakEffect::Uncloak { activate }),
            (CloakState::Landing { .. } | CloakState::Held { .. }, CloakEvent::Hidden) => (CloakState::Lifted, CloakEffect::Uncloak { activate: false }),
            (CloakState::Held { until, activate } | CloakState::Landing { until, activate, .. }, CloakEvent::Tick { now, background }) if until <= now => match background {
                Some(background) => (CloakState::Bare { background }, CloakEffect::ShowBare { activate, background }),
                None => (CloakState::Lifted, CloakEffect::Uncloak { activate }),
            },
            (CloakState::Landing { until, check, present, activate }, CloakEvent::Tick { now, .. }) if check <= now => (CloakState::Landing { until, check: now + LANDING_CHECK, present, activate }, CloakEffect::None),
            (CloakState::Bare { background: was }, CloakEvent::Tick { background: Some(background), .. }) if was != background => (CloakState::Bare { background }, CloakEffect::Repaint { background }),
            (CloakState::Bare { .. }, CloakEvent::Tick { background: None, .. }) => (CloakState::Lifted, CloakEffect::Clothe),
            (CloakState::Bare { .. }, CloakEvent::Lift | CloakEvent::Presented { .. } | CloakEvent::Hidden) => (CloakState::Lifted, CloakEffect::Clothe),
            (state, _) => (state, CloakEffect::None),
        }
    }
}

/// A window's cloak.
#[derive(Default)]
pub(crate) struct Cloak {
    state: Cell<CloakState>,
}

impl Cloak {
    /// Cloaks the window until `lift`, or `until` at the latest; with `activate` it takes
    /// the focus as the cloak lifts.
    pub(crate) fn hold(&self, window: &winit::window::Window, until: Instant, activate: bool) { self.apply(window, CloakEvent::Hold { until, activate }); }

    /// Whether the window still waits for its first frame, cloaked or bare: `lift` is owed.
    pub(crate) fn held(&self) -> bool { self.state.get() != CloakState::Lifted }

    /// Whether the next GPU frame is the one the window waits for (`presented`): it is held for
    /// one, or shows bare until one lands.
    pub(crate) fn awaits_gpu_frame(&self) -> bool { matches!(self.state.get(), CloakState::Held { .. } | CloakState::Bare { .. }) }

    /// A GPU frame was presented and finished on the GPU at `now`, `present` its swap chain
    /// count: the window stays cloaked until the compositor shows it (`lift_if_due`), or stops
    /// painting its background when it already shows bare.
    pub(crate) fn presented(&self, window: &winit::window::Window, now: Instant, present: Option<u32>) { self.apply(window, CloakEvent::Presented { now, present }); }

    /// Moves a held cloak's deadline, as when making the GPU took part of it.
    pub(crate) fn extend(&self, until: Instant) {
        self.state.set(self.state.get().step(CloakEvent::Extend { until }).0);
    }

    /// When the cloak next asks whether a landing frame is on screen, or gives up on a frame.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        match self.state.get() {
            CloakState::Held { until, .. } => Some(until),
            CloakState::Landing { until, check, .. } => Some(until.min(check)),
            CloakState::Lifted | CloakState::Bare { .. } => None,
        }
    }

    /// Its frame landed: uncloaks, or stops painting the background of a window shown bare.
    pub(crate) fn lift(&self, window: &winit::window::Window) { self.apply(window, CloakEvent::Lift); }

    /// Uncloaks a window that hid, without activating it.
    pub(crate) fn hidden(&self, window: &winit::window::Window) { self.apply(window, CloakEvent::Hidden); }

    /// Whether `lift_if_due` at `now` paints the window's background: its deadline passed, or it
    /// is bare.
    pub(crate) fn paints_at(&self, now: Instant) -> bool {
        match self.state.get() {
            CloakState::Held { until, .. } | CloakState::Landing { until, .. } => until <= now,
            CloakState::Bare { .. } => true,
            CloakState::Lifted => false,
        }
    }

    fn due(&self, now: Instant) -> bool {
        match self.state.get() {
            CloakState::Landing { until, check, .. } => until.min(check) <= now,
            _ => self.paints_at(now),
        }
    }

    /// Once `now` is past the deadline, shows the window without its frame, painted with its
    /// opaque `background` (8-bit sRGB) rather than the white DWM shows a window that drew
    /// nothing, and keeps it painted (exposed areas, a changed background) until its frame lands.
    /// A transparent window (no `background`) shows as it is. A landing frame uncloaks the
    /// window once `shown` says the compositor shows its present.
    pub(crate) fn lift_if_due(&self, window: &winit::window::Window, now: Instant, background: impl FnOnce() -> Option<[u8; 3]>, shown: impl FnOnce(u32) -> bool) {
        if !self.due(now) { return; }
        if let CloakState::Landing { present: Some(present), .. } = self.state.get() && shown(present) {
            self.apply(window, CloakEvent::Landed);
            return;
        }
        self.apply(window, CloakEvent::Tick { now, background: background() });
    }

    fn apply(&self, window: &winit::window::Window, event: CloakEvent) {
        let (next, effect) = self.state.get().step(event);
        self.state.set(next);
        match effect {
            CloakEffect::None => {}
            // A window DWM won't cloak shows as it is: nothing is held, and it activates now.
            CloakEffect::Cloak => {
                if !set(window, true) {
                    self.state.set(CloakState::Lifted);
                    if matches!(next, CloakState::Held { activate: true, .. }) { activate(window); }
                }
            }
            CloakEffect::Uncloak { activate: then } => {
                set(window, false);
                crate::marks::mark("window.uncloaked");
                if then { activate(window); }
            }
            CloakEffect::ShowBare { activate: then, background } => {
                bare::paint(window, background);
                set(window, false);
                crate::marks::mark("window.uncloaked.bare");
                if then { activate(window); }
                window.request_redraw();
            }
            CloakEffect::Repaint { background } => bare::paint(window, background),
            CloakEffect::Clothe => bare::stop(window),
        }
    }
}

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
