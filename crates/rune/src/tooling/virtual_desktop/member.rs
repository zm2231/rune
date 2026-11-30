//! What the `--desktop` composite asks of each of its windows, whatever its state type.

use serde_json::Value;

use crate::desktop::Slot;
use crate::desktop::displays::VirtualDesktop;
use crate::render::Gpu;
use crate::time::Instant;
use crate::tooling::{Kind, Trace};

/// What a window asked of the desktop while it drained its requests.
#[derive(Default)]
pub(crate) struct Changes {
    /// Shown or ordered in front: it goes to the top.
    pub(super) front: bool,
    /// It takes the keyboard.
    pub(super) keys: bool,
}

/// One window of a `--desktop` run, whatever its state type.
pub(crate) trait Member {
    fn key(&self) -> &str;
    /// x, y, width, height in global points.
    fn frame(&self) -> [f32; 4];
    fn visible(&self) -> bool;
    fn click_through(&self) -> bool;
    fn on_top(&self) -> bool;
    /// Corner radius in points.
    fn radius(&self) -> f32;
    fn shadow(&self) -> bool;
    fn features(&self) -> wgpu::Features;
    /// Its first frame: where it opens on `desktop` when it has no position.
    fn start(&mut self, desktop: &VirtualDesktop);
    fn trace_on(&mut self);
    /// Applies what the app asked since the last call (updates, show/hide, place, close).
    fn drain(&mut self, desktop: &VirtualDesktop, t: f64) -> Changes;
    /// Something asked of it since `drain`, such as by a focus change another window's drain made.
    fn pending(&self) -> bool;
    /// Its last frame no longer shows its state, size or input.
    fn stale(&self) -> bool;
    fn advance(&mut self, dt: f64);
    fn focus(&mut self, focused: bool);
    /// Resizes the window by `(dw, dh)` from the size where `(0, 0)` started.
    fn resize_by(&mut self, dw: f32, dh: f32);
    /// Pointer and keyboard input; pointer kinds at `at`, in window points.
    fn input(&mut self, kind: &Kind, at: (f32, f32));
    fn leave(&mut self);
    fn find(&self, key: &str) -> Option<(f32, f32)>;
    fn pointer(&self) -> Option<(f32, f32)>;
    fn shortcut(&self, shortcut: &crate::Shortcut) -> Result<(), crate::ShortcutError>;
    /// How reopening the app sees it.
    fn reopen_candidate(&self) -> crate::platform::reopen::Candidate;
    /// Runs `App::on_reopen`; true when it handled the reopen.
    fn reopen_hook(&mut self, has_visible_windows: bool) -> bool;
    /// Shows it in front with the keyboard, as the default reopen.
    fn reopen(&mut self) -> Changes;
    /// Runs `App::on_close_request` and closes the window unless it defers.
    fn close_requested(&mut self) {}
    /// Runs `App::on_quit_request` if live; returns `Some(QuitResponse)` when registered.
    fn quit_requested(&mut self) -> Option<crate::QuitResponse> { None }
    fn menu(&self, item: &str) -> Result<(), crate::MenuError>;
    fn popup_open(&self) -> bool;
    fn resolve_popup(&mut self, picked: Option<&str>) -> Result<(), crate::PopupMenuError>;
    fn file_dialog_open(&self) -> bool;
    fn resolve_file_dialog(&mut self, path: Option<std::path::PathBuf>) -> Result<(), crate::FileDialogError>;
    fn resolve_file_dialog_files(&mut self, paths: Option<Vec<std::path::PathBuf>>) -> Result<(), crate::FileDialogError>;
    /// Draws its frame into `slot`, `px` device pixels.
    fn render(&mut self, gpu: &Gpu, slot: &Slot, px: (u32, u32), dt: f64, update_ms: f64, frame_start: Instant);
    fn flush_interaction(&mut self);
    fn backdrop_dark(&self) -> Option<bool>;
    fn tree(&self, t: f64) -> Value;
    fn trace(&mut self, trace: &mut Trace, t_ms: f64, cpu_ms: f64);
    fn summary(&mut self, device: &wgpu::Device) -> Option<String>;
}
