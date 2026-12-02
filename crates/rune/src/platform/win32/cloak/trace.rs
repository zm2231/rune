//! `RUNE_CLOAK_LOG=1`: each step of a window's way on screen, on stderr, timed from the process's
//! start (`t=`, the clock launch marks use) and from the show (`+`): the show, when its GPU is
//! made, each frame it presents, when the GPU finishes them, when the compositor takes one
//! with DWM's composition count then, the uncloak and why, and the first presents after it with
//! when the GPU finished each. Every window's frames are logged with them (`rune-frame` lines,
//! timed from the process's start): each present and the rectangles it names, when the GPU finishes
//! it, each wait for the compositor to take a window's last frame and how it came back, so a
//! window whose frames stop shows where they stop, and when the GPU was seen to finish the frame
//! a new window is ready with. `rune-gpu` lines log which adapters DXGI lists and which one each
//! window's device is on, and each step that decides whether a window goes to the GPU.

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};

use crate::window::cloak::{CloakEffect, Reveal};
use crate::window::room::{Back, Take};


/// Presents after an uncloak that are logged.
const AFTER: u8 = 3;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RUNE_CLOAK_LOG").is_some_and(|v| v != "0"))
}

/// When the process started, so lines line up with launch marks and an app's own timings
/// (`rune::process_age`).
fn origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(|| {
        let now = crate::time::now();
        crate::tooling::process_age().and_then(|age| now.checked_sub(age)).unwrap_or(now)
    })
}

/// One window's show cycle, as logged.
#[derive(Default)]
pub(super) struct Trace {
    shown: Cell<Option<Instant>>,
    after: Cell<u8>,
}

/// What a line names: the window and the time since its show.
#[derive(Clone, Copy)]
pub(crate) struct Stamp {
    hwnd: usize,
    shown: Instant,
}

impl Stamp {
    pub(crate) fn line(self, what: &str) {
        let now = crate::time::now();
        eprintln!(
            "rune-cloak {:#x} t={:.3}s +{:.1}ms {what}",
            self.hwnd,
            now.saturating_duration_since(origin()).as_secs_f64(),
            now.saturating_duration_since(self.shown).as_secs_f64() * 1e3,
        );
    }
}

impl Trace {
    fn stamp(&self, hwnd: usize) -> Option<Stamp> {
        if !on() { return None; }
        self.shown.get().map(|shown| Stamp { hwnd, shown })
    }

    pub(super) fn show(&self, hwnd: usize, until: Instant) {
        if !on() { return; }
        origin();
        let now = crate::time::now();
        self.shown.set(Some(now));
        self.after.set(0);
        Stamp { hwnd, shown: now }.line(&format!("show, gives up at +{:.0}ms", until.saturating_duration_since(now).as_secs_f64() * 1e3));
    }

    /// Logs a present and returns the stamp its GPU finish is logged with, while the cycle is
    /// logged: cloaked, or among the first presents after the uncloak.
    pub(super) fn present(&self, hwnd: usize, cloaked: bool, frame: Option<u32>, present: Option<u32>) -> Option<Stamp> {
        let stamp = self.stamp(hwnd)?;
        let count = present.map_or_else(|| "no count".to_owned(), |p| format!("present {p}"));
        if cloaked {
            stamp.line(&format!("presented cloaked{} ({count})", frame.map_or_else(String::new, |f| format!(" frame {f}"))));
            return Some(stamp);
        }
        let after = self.after.get();
        if after == 0 || after > AFTER { return None; }
        self.after.set(after + 1);
        stamp.line(&format!("presented {after} after uncloak ({count})"));
        Some(stamp)
    }

    pub(super) fn taken(&self, hwnd: usize) {
        let Some(stamp) = self.stamp(hwnd) else { return };
        let dwm = dwm_frame().map_or_else(|| "unknown".to_owned(), |f| f.to_string());
        stamp.line(&format!("the compositor took the frame, dwm frame {dwm}"));
    }

    pub(super) fn step(&self, hwnd: usize, what: &str) {
        if let Some(stamp) = self.stamp(hwnd) { stamp.line(what); }
    }

    pub(super) fn effect(&self, hwnd: usize, effect: CloakEffect) {
        let Some(stamp) = self.stamp(hwnd) else { return };
        let what = match effect {
            CloakEffect::Uncloak { why: Reveal::Covered, .. } => "uncloaked: covered by a CPU frame or handed-over surface".to_owned(),
            CloakEffect::Uncloak { why: Reveal::Landed, .. } => "uncloaked: landed, the compositor took the frame".to_owned(),
            CloakEffect::Uncloak { why: Reveal::Finished, .. } => "uncloaked: gpu finished, the compositor didn't take it in time".to_owned(),
            CloakEffect::Uncloak { why: Reveal::GaveUp, .. } => "uncloaked: gave up, transparent".to_owned(),
            CloakEffect::Uncloak { why: Reveal::Hidden, .. } => "uncloaked: hidden".to_owned(),
            CloakEffect::ShowBare { background: [r, g, b], .. } => format!("uncloaked: gave up, bare rgb({r},{g},{b})"),
            CloakEffect::Clothe => "bare painting stops".to_owned(),
            CloakEffect::None | CloakEffect::Cloak | CloakEffect::Repaint { .. } => return,
        };
        stamp.line(&what);
        if effect.shows_gpu_window() { self.after.set(1); }
    }
}

/// DWM's count of composed frames: whether it composed at all while the window waited.
fn dwm_frame() -> Option<u64> {
    // SAFETY: fills one DWM_TIMING_INFO whose size it is given; a null window asks for the
    // desktop's composition.
    unsafe {
        let mut info: DWM_TIMING_INFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<DWM_TIMING_INFO>() as u32;
        (DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut info) >= 0).then_some(info.cFrame)
    }
}

fn window_id(window: &winit::window::Window) -> usize { super::super::hwnd(window).map_or(0, |h| h as usize) }

fn frame_line(hwnd: usize, what: &str) {
    let now = crate::time::now();
    eprintln!("rune-frame {hwnd:#x} t={:.3}s {what}", now.saturating_duration_since(origin()).as_secs_f64());
}

/// Logs a window's present, `present` its swap chain count and `rects` how many rectangles it
/// names (none for the whole window), and returns what logs the GPU finishing it.
pub(crate) fn frame_presented(window: &winit::window::Window, present: Option<u32>, rects: Option<usize>) -> Option<impl FnOnce() + Send + 'static> {
    if !on() { return None; }
    let hwnd = window_id(window);
    let name = present.map_or_else(|| "a present".to_owned(), |p| format!("present {p}"));
    let area = rects.map_or_else(|| "whole".to_owned(), |n| format!("{n} rects"));
    frame_line(hwnd, &format!("{name}, {area}"));
    Some(move || frame_line(hwnd, &format!("gpu finished {name}")))
}

/// Logs the host seeing that the GPU finished the frame a new window is ready with.
pub(crate) fn frame_ready(window: &winit::window::Window) {
    if on() { frame_line(window_id(window), "first frame finished: ready"); }
}

/// Logs what a window's next frame found in its swap chain (`window::room`).
pub(crate) fn frame_take(window: &winit::window::Window, take: Take) {
    if !on() { return; }
    let what = match take {
        Take::Draw => return,
        Take::Taken => "the compositor took the last frame: draws",
        Take::Later => "waits for the compositor to take the last frame",
    };
    frame_line(window_id(window), what);
}

pub(crate) fn frame_resize(window: &winit::window::Window, now: bool) {
    if !on() { return; }
    frame_line(window_id(window), if now { "resized: swap chain configured" } else { "resized while its frame is on the gpu: the next frame configures the swap chain" });
}

pub(crate) fn frame_resized_late(window: &winit::window::Window) {
    if !on() { return; }
    frame_line(window_id(window), "swap chain configured to the size it waited with");
}

fn gpu_line(hwnd: usize, what: &str) {
    let now = crate::time::now();
    eprintln!("rune-gpu {hwnd:#x} t={:.3}s {what}", now.saturating_duration_since(origin()).as_secs_f64());
}

/// Logs, once a process and on a thread of its own, every adapter DXGI lists: its description,
/// ids and flags.
fn gpu_adapters() {
    static LOGGED: OnceLock<()> = OnceLock::new();
    LOGGED.get_or_init(|| {
        let spawned = std::thread::Builder::new().name("rune-cloak-log".into()).spawn(|| match crate::gpu::pick::dxgi_adapters() {
            None => gpu_line(0, "dxgi: no factory"),
            Some(adapters) => {
                for (i, a) in adapters.iter().enumerate() {
                    gpu_line(0, &format!(
                        "dxgi adapter {i}: {:?} {:04x}:{:04x} subsys {:#010x} flags {:#x} software flag {}",
                        a.description, a.vendor, a.device, a.subsys, a.flags, if a.software() { "set" } else { "not set" },
                    ));
                }
            }
        });
        if spawned.is_err() { gpu_line(0, "dxgi: no thread to list the adapters on"); }
    });
}

/// Logs a step of a window's way to the GPU (`what`) for the window `hwnd` names; neither is
/// asked unless the log is on.
pub(crate) fn gpu_step(hwnd: impl FnOnce() -> usize, what: impl FnOnce() -> String) {
    if on() { gpu_line(hwnd(), &what()); }
}

/// Logs the adapter a window's device is on (`what` says which device), as wgpu describes it,
/// with every adapter DXGI lists the first time.
pub(crate) fn gpu_device(hwnd: impl FnOnce() -> usize, what: &str, adapter: &wgpu::Adapter) {
    if !on() { return; }
    gpu_adapters();
    let info = adapter.get_info();
    gpu_line(hwnd(), &format!("{what}: {:?} {:04x}:{:04x} wgpu {:?}", info.name, info.vendor, info.device, info.device_type));
}

/// Logs how a window's wait for the compositor came back.
pub(crate) fn frame_back(window: &winit::window::Window, back: Back) {
    if !on() { return; }
    let what = match back {
        Back::Taken => "wait back: the compositor took the last frame",
        Back::GaveUp => "wait back: gave up, the gpu had finished the last frame",
        Back::Again => "wait back: not taken, the gpu or a late frame's signal holds it: waits again",
        Back::Stale => return,
    };
    frame_line(window_id(window), what);
}
