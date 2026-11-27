use std::sync::Arc;

use crate::app::{Shared, WindowRequests};
use crate::compose::Compositor;
use crate::runtime::{AppDriver, HostRuntime, RuntimeCore, SharedWindowDefaults};
use crate::tooling::Kind;

pub(in super::super) type DesktopRenderArgs<'a> = crate::frame::compositor::CompositorArgs<'a>;

pub(in super::super) trait DesktopApp {
    fn rt(&self) -> &RuntimeCore;
    fn rt_mut(&mut self) -> &mut RuntimeCore;
    fn with_driver(&mut self, f: &mut dyn FnMut(&mut RuntimeCore, &mut dyn AppDriver));
    fn run_on_close_request(&mut self) -> Option<crate::CloseResponse>;
    fn run_on_quit_request(&mut self, reason: crate::QuitReason) -> Option<crate::QuitResponse>;
    fn run_on_close(&mut self);
    fn run_on_reopen(&mut self, has_visible_windows: bool) -> bool;
    fn run_on_power(&mut self, event: crate::PowerEvent);
    fn drain_updates(&mut self, menus: &mut crate::native_menu::MenuGuard) -> WindowRequests;
    fn has_updates(&self) -> bool;
    fn is_shared_stale(&self) -> bool;
    fn has_pending_shared_windows(&self) -> bool;
    fn take_pending_shared_windows(&mut self) -> Vec<crate::AnyWindowSpec>;
    fn has_compositor(&self) -> bool;
    fn compositor_features(&self) -> wgpu::Features;
    fn render_compositor(&mut self, args: DesktopRenderArgs<'_>) -> bool;
    fn compositor_summary(&mut self, device: &wgpu::Device) -> Option<String>;
    #[cfg(test)]
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

impl dyn DesktopApp + '_ {
    pub(super) fn driver<R>(&mut self, f: impl FnOnce(&mut RuntimeCore, &mut dyn AppDriver) -> R) -> R {
        let mut f = Some(f);
        let mut out = None;
        self.with_driver(&mut |core, app| {
            out = Some(f.take().unwrap()(core, app));
        });
        out.unwrap()
    }

    pub(super) fn content_height(&mut self) -> f32 { self.driver(|rt, app| rt.content_height(app)) }
    pub(super) fn set_live_visible(&mut self, visible: bool) { self.driver(|rt, app| rt.set_live_visible(app, visible)); }
    pub(super) fn cancel_popups(&mut self) { self.driver(|rt, app| rt.cancel_popups(app)); }
    pub(super) fn cancel_file_dialogs(&mut self) { self.driver(|rt, app| rt.cancel_file_dialogs(app)); }
    pub(super) fn open_popup_headless(&mut self) { self.driver(|rt, app| rt.open_popup_headless(app)); }
    pub(super) fn resolve_popup(&mut self, picked: Option<&str>) -> Result<(), crate::PopupMenuError> {
        self.driver(|rt, app| rt.resolve_popup(app, picked))
    }
    pub(super) fn frame(&mut self, dt: f64) -> bool { self.driver(|rt, app| rt.frame(app, dt)) }
    pub(super) fn window_focus(&mut self, focused: bool) { self.driver(|rt, app| rt.window_focus(app, focused)); }
    pub(super) fn script_input(&mut self, kind: &Kind, at: (f32, f32)) {
        self.driver(|rt, app| { crate::tooling::script_input(rt, app, kind, at); });
    }
}

pub(in super::super) struct TypedDesktopApp<S: 'static> {
    pub(in super::super) rt: HostRuntime<S>,
    pub(in super::super) shared: Arc<Shared<S>>,
    pub(in super::super) shared_defaults: Option<SharedWindowDefaults>,
    pub(in super::super) comp: Option<Box<dyn Compositor<S>>>,
    pub(in super::super) on_close_request: Option<fn(&mut S, &mut crate::Tx) -> crate::CloseResponse>,
    pub(in super::super) on_quit_request: Option<crate::app::QuitRequestHook<S>>,
    pub(in super::super) on_close: Option<fn(&mut S, &mut crate::Tx)>,
    pub(in super::super) on_reopen: Option<fn(&mut S, bool, &mut crate::Tx) -> bool>,
    pub(in super::super) on_power: Option<crate::power::OnPower<S>>,
}

impl<S: 'static> DesktopApp for TypedDesktopApp<S> {
    fn rt(&self) -> &RuntimeCore { self.rt.core() }
    fn rt_mut(&mut self) -> &mut RuntimeCore { self.rt.core_mut() }
    fn with_driver(&mut self, f: &mut dyn FnMut(&mut RuntimeCore, &mut dyn AppDriver)) {
        self.rt.with_driver(f);
    }
    fn run_on_close_request(&mut self) -> Option<crate::CloseResponse> {
        let f = self.on_close_request?;
        let mut resp = crate::CloseResponse::Close;
        self.rt.update(|s, tx| resp = f(s, tx));
        Some(resp)
    }
    fn run_on_quit_request(&mut self, reason: crate::QuitReason) -> Option<crate::QuitResponse> {
        let hook = self.on_quit_request?;
        let mut resp = crate::QuitResponse::Quit;
        self.rt.update(|s, tx| resp = hook.call(s, reason, tx));
        Some(resp)
    }
    fn run_on_close(&mut self) {
        if let Some(f) = self.on_close { self.rt.update(f); }
    }
    fn run_on_reopen(&mut self, has_visible_windows: bool) -> bool {
        let Some(f) = self.on_reopen else { return false };
        let mut handled = false;
        self.rt.update(|s, tx| handled = f(s, has_visible_windows, tx));
        handled
    }
    fn run_on_power(&mut self, event: crate::PowerEvent) {
        if let Some(f) = self.on_power { self.rt.update(|s, tx| f(s, event, tx)); }
    }
    fn drain_updates(&mut self, menus: &mut crate::native_menu::MenuGuard) -> WindowRequests {
        let reqs = self.shared.drain(|f| {
            self.rt.update_if(f);
            menus.drain();
        });
        self.rt.sync_shared_revision();
        reqs
    }
    fn has_updates(&self) -> bool { self.shared.has_updates() || self.rt.is_shared_stale() }
    fn is_shared_stale(&self) -> bool { self.rt.is_shared_stale() }
    fn has_pending_shared_windows(&self) -> bool {
        !self.rt.core().host.pending_shared_windows.is_empty() || self.shared.has_shared_windows()
    }
    fn take_pending_shared_windows(&mut self) -> Vec<crate::AnyWindowSpec> {
        let from_handle = self.shared.take_shared_windows();
        self.rt.take_pending_shared_windows(Arc::new(|| {}), self.shared_defaults.as_ref(), from_handle)
    }
    fn has_compositor(&self) -> bool { self.comp.is_some() }
    fn compositor_features(&self) -> wgpu::Features {
        self.comp.as_ref().map_or(wgpu::Features::empty(), |c| c.features())
    }
    fn render_compositor(&mut self, args: DesktopRenderArgs<'_>) -> bool {
        let Some(comp) = self.comp.as_deref_mut() else { return false };
        self.rt.with_runtime_mut(|rt| crate::frame::compositor::render(Some(comp), rt, args))
    }
    fn compositor_summary(&mut self, device: &wgpu::Device) -> Option<String> {
        self.comp.as_mut().and_then(|c| c.summary(device))
    }
    #[cfg(test)]
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
}
