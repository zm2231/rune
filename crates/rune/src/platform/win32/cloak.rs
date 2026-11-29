//! Keeps a window off screen until its first frame lands. Windows shows a window before
//! anything presents into it, and DWM fills that empty client area white for a frame or more
//! (Hex #850). Cloaked, DWM composes the window and it takes paints and presents, but nothing
//! of it reaches the screen. As OpenCode Desktop's windows stay hidden until their content is
//! ready, or a timeout shows them anyway (`packages/desktop/src/main/windows/reveal-machine.ts`).
//!
//! A window that should take the focus doesn't take it as it shows: activating it starts the
//! thread's text services (TSF), about 7,500 µs on the UI thread, and that would come before the
//! frame. It shows without activating and activates as the cloak lifts, once its frame is up.

#![allow(unsafe_code)]

mod bare;

use std::cell::Cell;
use std::time::Instant;

use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};

/// Whether DWM keeps the window off screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CloakState {
    /// On screen with a frame (or hidden the ordinary way).
    #[default]
    Lifted,
    /// Cloaked until its frame lands, or `until` at the latest; `activate` when it takes the
    /// focus as it comes on screen; `first` while it has never shown a frame.
    Held { until: Instant, activate: bool, first: bool },
    /// On screen before its first frame, painted with `background` (8-bit sRGB) until it lands.
    Bare { background: [u8; 3] },
}

pub(crate) enum CloakEvent {
    /// Shown before its frame: cloak until `until` at the latest, then activate it if asked;
    /// `first` when it has never shown a frame.
    Hold { until: Instant, activate: bool, first: bool },
    /// Making the GPU took part of the wait: give up at `until` instead.
    Extend { until: Instant },
    /// Its frame landed.
    Lift,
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
            (CloakState::Lifted, CloakEvent::Hold { until, activate, first }) => (CloakState::Held { until, activate, first }, CloakEffect::Cloak),
            (CloakState::Held { activate: was, first, .. }, CloakEvent::Hold { until, activate, .. }) => (CloakState::Held { until, activate: was || activate, first }, CloakEffect::None),
            (CloakState::Held { activate, first, .. }, CloakEvent::Extend { until }) => (CloakState::Held { until, activate, first }, CloakEffect::None),
            (CloakState::Held { activate, .. }, CloakEvent::Lift) => (CloakState::Lifted, CloakEffect::Uncloak { activate }),
            (CloakState::Held { .. }, CloakEvent::Hidden) => (CloakState::Lifted, CloakEffect::Uncloak { activate: false }),
            (CloakState::Held { until, activate, first: true }, CloakEvent::Tick { now, background: Some(background) }) if until <= now => (CloakState::Bare { background }, CloakEffect::ShowBare { activate, background }),
            (CloakState::Held { until, activate, .. }, CloakEvent::Tick { now, .. }) if until <= now => (CloakState::Lifted, CloakEffect::Uncloak { activate }),
            (CloakState::Bare { background: was }, CloakEvent::Tick { background: Some(background), .. }) if was != background => (CloakState::Bare { background }, CloakEffect::Repaint { background }),
            (CloakState::Bare { .. }, CloakEvent::Tick { background: None, .. }) => (CloakState::Lifted, CloakEffect::Clothe),
            (CloakState::Bare { .. }, CloakEvent::Lift | CloakEvent::Hidden) => (CloakState::Lifted, CloakEffect::Clothe),
            (state, _) => (state, CloakEffect::None),
        }
    }
}

/// A window's cloak.
#[derive(Default)]
pub(crate) struct Cloak {
    state: Cell<CloakState>,
    framed: Cell<bool>,
}

impl Cloak {
    /// Cloaks the window until `lift`, or `until` at the latest; with `activate` it takes
    /// the focus as the cloak lifts.
    pub(crate) fn hold(&self, window: &winit::window::Window, until: Instant, activate: bool) { self.apply(window, CloakEvent::Hold { until, activate, first: !self.framed.get() }); }

    /// Whether the window still waits for its first frame, cloaked or bare: `lift` is owed.
    pub(crate) fn held(&self) -> bool { self.state.get() != CloakState::Lifted }

    /// Moves a held cloak's deadline, as when making the GPU took part of it.
    pub(crate) fn extend(&self, until: Instant) {
        self.state.set(self.state.get().step(CloakEvent::Extend { until }).0);
    }

    /// When the cloak gives up on a frame.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        match self.state.get() {
            CloakState::Held { until, .. } => Some(until),
            CloakState::Lifted | CloakState::Bare { .. } => None,
        }
    }

    /// Its frame landed: uncloaks, or stops painting the background of a window shown bare.
    pub(crate) fn lift(&self, window: &winit::window::Window) {
        self.framed.set(true);
        self.apply(window, CloakEvent::Lift);
    }

    /// Uncloaks a window that hid, without activating it.
    pub(crate) fn hidden(&self, window: &winit::window::Window) { self.apply(window, CloakEvent::Hidden); }

    /// Once `now` is past the deadline, shows the window without its frame, painted with its
    /// opaque `background` (8-bit sRGB) rather than the white DWM shows a window that drew
    /// nothing, and keeps it painted (exposed areas, a changed background) until its frame lands.
    /// A transparent window (no `background`) shows as it is.
    pub(crate) fn lift_if_due(&self, window: &winit::window::Window, now: Instant, background: impl FnOnce() -> Option<[u8; 3]>) {
        let due = match self.state.get() {
            CloakState::Held { until, .. } => until <= now,
            CloakState::Bare { .. } => true,
            CloakState::Lifted => false,
        };
        if due { self.apply(window, CloakEvent::Tick { now, background: background() }); }
    }

    fn apply(&self, window: &winit::window::Window, event: CloakEvent) {
        let was = self.state.get();
        let label = match &event { CloakEvent::Hold { .. } => "hold", CloakEvent::Extend { .. } => "extend", CloakEvent::Lift => "lift", CloakEvent::Hidden => "hidden", CloakEvent::Tick { .. } => "tick" };
        let (next, effect) = self.state.get().step(event);
        if label != "tick" || effect != CloakEffect::None {
            eprintln!("rune-probe {:>8.3}s hwnd={:?} cloak {label}: {was:?} -> {next:?} {effect:?}\n{}", probe_t(), super::hwnd(window), std::backtrace::Backtrace::force_capture());
        }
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
    let hr = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&raw const value).cast(), 4) };
    eprintln!("rune-probe {:>8.3}s hwnd={hwnd:?} DWMWA_CLOAK={cloaked} hr={hr:#x}", probe_t());
    hr >= 0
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

fn probe_t() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(crate::time::now).elapsed().as_secs_f64()
}
