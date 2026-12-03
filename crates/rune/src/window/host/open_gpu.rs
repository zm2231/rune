//! A GPU-drawn window's device, surface and renderer, and the window made around them with its
//! first frame.

use std::sync::{Arc, atomic::Ordering};

use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use super::Host;
use super::create::{alpha_mode, alpha_pass};
use crate::render::{Gpu, Renderer, SurfaceSetupError, format_window_setup_error};
use crate::window::chrome::sync_chrome_core;
#[cfg(target_os = "macos")]
use crate::window::chrome::mac;
use crate::window::handle::native_window_number;
use crate::window::state::FirstFrame;
#[cfg(target_os = "macos")]
use crate::window::surface::LaunchDrawables;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::window::surface::native;
#[cfg(target_os = "windows")]
use crate::window::surface::win;
use crate::window::surface::{
    Backoff, HiddenPace, LoopFrame, Native, Redraw, SurfaceRetries, TimerFrame, Win, configure_checked,
    drawable_size, max_surface_dim, rebuild_renderer_core, surface_config,
};
#[cfg(target_os = "windows")]
use crate::window::win32::{covered_draw::CoveredDraw, handover};
#[cfg(target_os = "macos")]
use crate::window::WakeEvent;
use crate::window::sync_screen_origin_core;

/// What `Host::try_create` made before the GPU: the native window and the pieces its `Win` takes.
pub(super) struct Opening {
    pub(super) window: Arc<Window>,
    pub(super) a11y: Option<crate::a11y::Adapter>,
    pub(super) built: bool,
    pub(super) launcher: bool,
    pub(super) visible: bool,
    #[cfg(target_os = "macos")]
    pub(super) focus: bool,
    #[cfg(target_os = "macos")]
    pub(super) panel: Option<crate::platform::macos::Panel>,
    #[cfg(target_os = "macos")]
    pub(super) drop_target: Option<crate::platform::macos::drop::DropTarget>,
    #[cfg(target_os = "windows")]
    pub(super) a11y_start: native::A11yStart,
    #[cfg(target_os = "windows")]
    pub(super) frame: Option<crate::platform::win32::CustomFrame>,
    #[cfg(target_os = "windows")]
    pub(super) cloak: crate::platform::win32::Cloak,
}

/// A window's device (shared or its own), its configured surface and its renderer.
pub(super) struct GpuBuilt {
    gpu: Arc<Gpu>,
    renderer: Renderer,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    #[cfg(target_os = "macos")]
    launch_drawables: LaunchDrawables,
    #[cfg(target_os = "windows")]
    dcomp_handover: Option<crate::platform::win32::dcomp_handover::Handover>,
}

/// Why a window has no GPU: the error it fails with, or (Linux) a transparent window's setup
/// error that a CPU-drawn window may stand in for.
pub(super) enum Unbuilt {
    Failed(String),
    #[cfg(target_os = "linux")]
    CpuFallback(SurfaceSetupError),
}

impl From<String> for Unbuilt {
    fn from(error: String) -> Self { Self::Failed(error) }
}

impl Host {
    /// The device, surface and renderer for `window`: the window's own device if it kept one,
    /// else the shared one when it serves the window, else a new one down the fallback chain.
    pub(super) fn build_gpu(
        &mut self,
        window: &Arc<Window>,
        #[cfg(target_os = "windows")] launcher: bool,
        #[cfg(target_os = "linux")] visible: bool,
    ) -> Result<GpuBuilt, Unbuilt> {
        crate::marks::mark("gpu.begin");
        let phys = window.inner_size();
        let srgb_blend = self.app.rt().srgb_blend();
        let prewarm_effects = self.prewarm_effects;
        let frame_latency = crate::window::frame_latency(self.frame_latency);
        let features = self.app.compositor_features();
        let transparent = self.options.transparent;
        // A window with a client-side frame keeps its pixels' alpha for the frame's corner arcs;
        // one under a compositor that draws the decorations itself keeps the surface it always had.
        let client_frame = self.client_frame(&window);
        #[cfg(target_os = "windows")]
        let dcomp_handover = if ((self.resize_sync_enabled() && !transparent && !launcher)
            || (cfg!(feature = "windows-system-material") && transparent))
            && matches!(Gpu::dx12_swapchain_kind(), wgpu::Dx12SwapchainKind::DxgiFromVisual)
        {
            crate::platform::win32::hwnd(&window)
                .and_then(|hwnd| crate::platform::win32::dcomp_handover::Handover::new(hwnd as isize).ok())
        } else {
            None
        };
        #[cfg(target_os = "windows")]
        let dcomp_visual = dcomp_handover.as_ref().map(|h| h.visual());
        #[allow(unsafe_code)]
        let make_surface = |instance: &wgpu::Instance| {
            #[cfg(target_os = "windows")]
            if let Some(visual) = dcomp_visual {
                // SAFETY: `dcomp_handover` lives in `Win::native.mode` as long as this surface.
                return unsafe {
                    instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CompositionVisual(visual))
                }
                .map_err(|e| e.to_string());
            }
            instance.create_surface(window.clone()).map_err(|e| e.to_string())
        };
        let setup_surface = |gpu: &Gpu, surface: &wgpu::Surface<'_>, prewarmed: Option<Renderer>| -> Result<_, SurfaceSetupError> {
            let initial = drawable_size(None, (phys.width, phys.height), max_surface_dim(Some(gpu)));
            let (mut config, translucent) = surface_config(surface, &gpu.adapter, initial, srgb_blend)
                .ok_or_else(|| SurfaceSetupError::unsupported("the GPU adapter can't present to this window"))?;
            config.desired_maximum_frame_latency = frame_latency;
            #[cfg(target_os = "macos")]
            let launch_drawables = LaunchDrawables::cap(&mut config);
            if transparent || client_frame {
                config.alpha_mode = alpha_mode(transparent, client_frame, translucent);
            }
            // A refused configuration (the driver's, or a device that is gone) leaves a surface
            // wgpu panics on its next drawable; on a live device with an automatic pick, the
            // fallback chain moves on to the next adapter.
            configure_checked(surface, gpu, &config)
                .map_err(|error| SurfaceSetupError::from_configure("the window's GPU surface refused its configuration", error))?;
            crate::marks::mark("gpu.surface");
            let target_format = if srgb_blend { config.format.remove_srgb_suffix() } else { config.format };
            crate::marks::mark("renderer.begin");
            let mut renderer = match prewarmed {
                Some(mut renderer) => {
                    renderer.try_set_format(&gpu.device, target_format).map_err(SurfaceSetupError::from_shader)?;
                    renderer
                }
                None => Renderer::try_new_classified(&gpu.device, target_format).map_err(SurfaceSetupError::from_shader)?,
            };
            crate::marks::note("uber", renderer.uber_shader());
            crate::marks::mark("renderer.ready");
            renderer.attach_gpu(gpu);
            renderer.set_srgb_blend(srgb_blend);
            renderer.set_prewarm_effects(prewarm_effects);
            #[cfg(target_os = "macos")]
            return Ok((config, launch_drawables, renderer));
            #[cfg(not(target_os = "macos"))]
            Ok((config, renderer))
        };
        // A device that died while this window was closed draws nothing: release it and any
        // compositor resources on it before making another (D3D12 keeps a removed device alive per
        // adapter until every resource made on it is dropped).
        if self.gpu.as_ref().is_some_and(|(gpu, _)| gpu.is_lost()) {
            self.gpu = None;
            self.app.release_compositor_gpu();
        }
        let (gpu, surface, configured) = match self.gpu.take() {
            Some((gpu, renderer)) => {
                let surface = match make_surface(&gpu.instance) {
                    Ok(surface) => surface,
                    Err(error) => {
                        drop((renderer, gpu));
                        self.app.release_compositor_gpu();
                        return Err(error.into());
                    }
                };
                match setup_surface(&gpu, &surface, Some(renderer)) {
                    Ok(configured) => (gpu, surface, configured),
                    Err(err) => {
                        use crate::gpu::fallback::Decision;
                        match crate::gpu::fallback::decide(Gpu::env_fallback_policy(), err.kind) {
                            Decision::Stop => {
                                if err.kind == crate::gpu::fallback::Failure::DeviceLost {
                                    self.gpu_pool.borrow_mut().forget(&gpu);
                                }
                                drop((surface, gpu));
                                self.app.release_compositor_gpu();
                                return Err(format_window_setup_error(err).into());
                            }
                            Decision::MoveOn => {
                                if self.is_terminal_gpu_policy() {
                                    self.gpu_pool.borrow_mut().forget(&gpu);
                                    drop((surface, gpu));
                                    self.app.release_compositor_gpu();
                                    return Err(format_window_setup_error(err).into());
                                }
                                let instance = gpu.instance.clone();
                                let first_info = gpu.adapter.get_info();
                                let excluded = Gpu::candidate_info(0, &gpu.adapter, Some(&surface));
                                self.gpu_pool.borrow_mut().forget(&gpu);
                                drop((surface, gpu));
                                self.app.release_compositor_gpu();
                                let (gpu, surface, configured) = Gpu::for_surface_setup_excluding(
                                    instance, excluded, first_info, err.kind, err.message, features, transparent, make_surface,
                                    |gpu, surface| setup_surface(gpu, surface, None),
                                ).map_err(format_window_setup_error)?;
                                let gpu = Arc::new(gpu);
                                self.gpu_pool.borrow_mut().add(&gpu);
                                crate::render::surface_gpu(&gpu);
                                (gpu, surface, configured)
                            }
                        }
                    }
                }
            }
            None => {
                // A shared device that can't composite this window's translucent pixels gets its own.
                let mut serving = None;
                let cached = self.gpu_pool.borrow().find(|gpu| {
                    serving = make_surface(&gpu.instance).ok().filter(|surface| crate::render::translucency::serves(gpu, surface, features, transparent));
                    serving.is_some()
                }).zip(serving);
                if let Some((gpu, surface)) = cached {
                    match setup_surface(&gpu, &surface, None) {
                        Ok(configured) => (gpu, surface, configured),
                        Err(err) => {
                            use crate::gpu::fallback::Decision;
                            match crate::gpu::fallback::decide(Gpu::env_fallback_policy(), err.kind) {
                                Decision::Stop => {
                                    if err.kind == crate::gpu::fallback::Failure::DeviceLost {
                                        self.gpu_pool.borrow_mut().forget(&gpu);
                                    }
                                    return Err(format_window_setup_error(err).into());
                                }
                                Decision::MoveOn => {
                                    if self.is_terminal_gpu_policy() {
                                        self.gpu_pool.borrow_mut().forget(&gpu);
                                        drop((surface, gpu));
                                        return Err(format_window_setup_error(err).into());
                                    }
                                    let instance = gpu.instance.clone();
                                    let first_info = gpu.adapter.get_info();
                                    let excluded = Gpu::candidate_info(0, &gpu.adapter, Some(&surface));
                                    self.gpu_pool.borrow_mut().forget(&gpu);
                                    drop((surface, gpu));
                                    let (gpu, surface, configured) = Gpu::for_surface_setup_excluding(
                                        instance, excluded, first_info, err.kind, err.message, features, transparent, make_surface,
                                        |gpu, surface| setup_surface(gpu, surface, None),
                                    ).map_err(format_window_setup_error)?;
                                    let gpu = Arc::new(gpu);
                                    self.gpu_pool.borrow_mut().add(&gpu);
                                    crate::render::surface_gpu(&gpu);
                                    (gpu, surface, configured)
                                }
                            }
                        }
                    }
                } else {
                    #[cfg(target_os = "linux")]
                    let (gpu, surface, configured) = match Gpu::for_surface_setup_with_latch(
                        self.terminal_loss.latch(), features, transparent, make_surface, setup_surface,
                    ) {
                        Ok(ok) => ok,
                        Err(err) => {
                            if !self.is_terminal_gpu_policy() && self.effective_cpu_first().transparent_gpu_fallback(
                                visible,
                                transparent,
                                crate::gpu::pick::env_policy(),
                                err.kind,
                            ) {
                                return Err(Unbuilt::CpuFallback(err));
                            }
                            return Err(format_window_setup_error(err).into());
                        }
                    };
                    #[cfg(not(target_os = "linux"))]
                    let (gpu, surface, configured) = Gpu::for_surface_setup_with_latch(
                        self.terminal_loss.latch(), features, transparent, make_surface, setup_surface,
                    ).map_err(format_window_setup_error)?;
                    let gpu = Arc::new(gpu);
                    self.gpu_pool.borrow_mut().add(&gpu);
                    crate::render::surface_gpu(&gpu);
                    (gpu, surface, configured)
                }
            }
        };
        #[cfg(target_os = "macos")]
        let (config, launch_drawables, renderer) = configured;
        #[cfg(not(target_os = "macos"))]
        let (config, renderer) = configured;
        Ok(GpuBuilt {
            gpu,
            renderer,
            surface,
            config,
            #[cfg(target_os = "macos")]
            launch_drawables,
            #[cfg(target_os = "windows")]
            dcomp_handover,
        })
    }

    /// Makes the `Win` around `opening`'s window on `gpu_built` and draws (macOS) or asks for its
    /// first frame.
    pub(super) fn attach_gpu(&mut self, event_loop: &ActiveEventLoop, opening: Opening, gpu_built: GpuBuilt) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        let GpuBuilt { gpu, renderer, surface, config, launch_drawables } = gpu_built;
        #[cfg(target_os = "windows")]
        let GpuBuilt { gpu, renderer, surface, config, dcomp_handover } = gpu_built;
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let GpuBuilt { gpu, renderer, surface, config } = gpu_built;
        let Opening { window, a11y, built, launcher, visible, .. } = opening;
        #[cfg(target_os = "macos")]
        let Opening { focus, panel, drop_target, .. } = opening;
        #[cfg(target_os = "windows")]
        let Opening { a11y_start, frame, cloak, .. } = opening;
        #[cfg(target_os = "windows")]
        crate::platform::win32::gpu_device(|| crate::platform::win32::hwnd(&window).map_or(0, |h| h as usize), "opens on the GPU", &gpu.adapter);
        #[cfg(target_os = "windows")]
        crate::platform::win32::gpu_step(|| crate::platform::win32::hwnd(&window).map_or(0, |h| h as usize), || format!("its surface: {:?} (views {:?}), {:?}, {:?}", config.format, config.view_formats, config.alpha_mode, config.present_mode));
        if self.options.transparent {
            if config.alpha_mode == wgpu::CompositeAlphaMode::Opaque {
                eprintln!("transparency unavailable for {}; using an opaque window", self.native_handle.key());
            }
            self.app.rt_mut().transparent = config.alpha_mode != wgpu::CompositeAlphaMode::Opaque;
        }
        let srgb_blend = self.app.rt().srgb_blend();
        let target_format = if srgb_blend { config.format.remove_srgb_suffix() } else { config.format };
        self.terminal_loss.attach_gpu(&gpu);
        self.gpu = Some((gpu, renderer));
        let (gpu, renderer) = self.gpu.as_mut().unwrap();
        rebuild_renderer_core(&gpu.device, renderer, target_format, self.app.rt_mut());
        #[cfg(target_os = "macos")]
        crate::platform::macos::pin_contents_top_left(&surface, self.macos_window.color_space);
        #[cfg(target_os = "macos")]
        crate::platform::macos::window_shape::apply_corners(&window, &self.macos_window, self.options.transparent, self.options.borderless);
        // Metal's PostMultiplied mode only makes CAMetalLayer non-opaque; Core Animation
        // still composites premultiplied pixels. Other backends follow wgpu's straight-alpha contract.
        let alpha = alpha_pass(gpu, self.options.transparent, &config, target_format);
        let scale = window.scale_factor() as f32;
        {
            let rt = self.app.rt_mut();
            rt.set_system_dark(crate::platform::preferences::window_dark(&window, self.args.theme.as_deref()));
            rt.set_viewport((config.width as f32 / scale, config.height as f32 / scale), scale);
            if (self.shown || launcher) && !built {
                // Reopening paints the settled state in the first frame (guarantee 8).
                rt.settle_all();
            }
        }
        self.shown = true;
        if visible { self.life.show(); }
        self.idle = true;
        self.app.set_live_visible(visible);
        *self.native_handle.native.window.lock().unwrap() = Arc::downgrade(&window);
        self.native_handle.native.number.store(native_window_number(&window).unwrap_or(0), Ordering::Release);
        #[cfg(target_os = "macos")]
        let resamples = crate::platform::macos::window_shape::resamples(&window, self.options.transparent);
        #[cfg(target_os = "macos")]
        let hook_log = self.present_log.clone()
            .or_else(|| resamples.then(|| Arc::new(crate::frame::present_time::metal::Log::untraced())));
        #[cfg(target_os = "macos")]
        let present = hook_log.clone().and_then(|log| crate::frame::present_time::metal::LayerHook::attach(&surface, log));
        #[cfg(target_os = "macos")]
        let shadow = hook_log.clone().filter(|_| resamples && present.is_some())
            .and_then(|log| crate::platform::macos::window_shape::Shadow::new(&window, log, visible || launcher));
        #[cfg(target_os = "macos")]
        if self.args.trace.is_some() && present.is_none() { eprintln!("rune: trace: this surface reports no present times"); }
        #[cfg(target_os = "macos")]
        let fn_key = if self.app.rt().modifier_keys() { crate::input::fn_key::FnKey::new(&window) } else { None };
        #[cfg(target_os = "macos")]
        let media_keys = if self.app.rt().media_keys() {
            let handle = self.native_handle.clone();
            crate::input::media_keys::MediaKeys::new(&window, Arc::new(move || handle.send(WakeEvent::App)))
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        let full_screen = mac::FullScreenWatch::new(&window);
        #[cfg(target_os = "macos")]
        let prime = if visible && panel.is_none() { native::Prime::launching() } else { native::Prime::Steady };
        #[cfg(target_os = "macos")]
        let native = Native {
            // A window whose first frame is drawn here, at once (`prime`), gets its display link
            // after that frame. `RUNE_PACING_BEFORE_FRAME` keeps the old order.
            pacing: if prime.presumes() && std::env::var_os("RUNE_PACING_BEFORE_FRAME").is_none() { None } else { crate::platform::display_link::DisplayLink::new(&window, self.frame_wake.clone()).map(|p| p.with_ambient_period(self.ambient_period)) },
            present,
            present_log: hook_log,
            shadow,
            panel,
            materials: crate::system_material::macos::Materials::new(),
            hosts: crate::native_view::macos::Hosts::new(),
            help: Default::default(),
            full_screen,
            fn_key,
            media_keys,
            prime,
            launch_drawables,
            _spot: crate::platform::macos::traffic_lights::Spot::new(&window),
            _drop: drop_target,
            _dock: crate::taskbar::dock::DockCount::new(u64::from(window.id())),
        };
        // Making the GPU and surface took part of the cloak's wait; the frame gets all of it.
        #[cfg(target_os = "windows")]
        cloak.extend(&window, crate::time::now() + win::READY_FALLBACK);
        #[cfg(target_os = "windows")]
        let native = {
            let mode = match dcomp_handover {
                Some(handover) => handover::SurfaceMode::Rebinding { handover, done: None },
                None => handover::SurfaceMode::Gpu,
            };
            let last_maximized = window.is_maximized();
            Native { cloak, frame, mode, a11y_start, last_maximized, ..Default::default() }
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let native = Native::default();
        let initial_mode = if self.gpu.as_ref().is_some_and(|(gpu, _)| gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu) {
            crate::gpu::fallback::GpuMode::Software
        } else {
            crate::gpu::fallback::GpuMode::Hardware
        };
        self.win = Some(Win {
            a11y,
            native,
            first_frame: FirstFrame::opened(crate::time::now()),
            first_finished: Default::default(),
            surface: Some(surface),
            config,
            surface_ok: true,
            surface_retries: SurfaceRetries::for_mode(initial_mode),
            window,
            backoff: Backoff::default(),
            hidden_pace: HiddenPace::default(),
            cursor: crate::cursor::os::OsCursor::new(),
            alpha,
            corners: None,
            timer_frame: TimerFrame::default(),
            loop_frame: LoopFrame::default(),
            presented: None,
            #[cfg(target_os = "windows")]
            covered_draw: CoveredDraw::Current,
            redraw: std::cell::Cell::new(Redraw::Idle),
        });
        if launcher { self.win.as_mut().unwrap().first_frame.prepare(crate::time::now()); }
        self.app.rt_mut().set_renderer_kind(crate::RendererKind::Gpu);
        self.sync_window_backdrop(false);
        self.apply_placement(event_loop);
        #[cfg(target_os = "macos")]
        if visible && let Some(w) = &mut self.win && w.native.panel.is_some() { w.show(focus); }
        if !self.announce_created(true) { return Ok(()); }
        if let (Some(w), Some((gpu, ..))) = (self.win.as_mut(), self.gpu.as_ref()) {
            #[cfg(target_os = "macos")]
            if let Some(pacing) = &mut w.native.pacing { pacing.update_display(&w.window); }
            let size = w.window.inner_size();
            let scale = w.window.scale_factor() as f32;
            if size.width > 0 && size.height > 0 {
                w.resize_surface(Some(&**gpu), size);
                self.app.rt_mut().set_viewport((w.config.width as f32 / scale, w.config.height as f32 / scale), scale);
            }
            sync_chrome_core(self.app.rt_mut(), w, self.chrome, self.titlebar);
            sync_screen_origin_core(self.app.rt_mut(), &w.window);
            if w.window.has_focus() {
                self.app.window_focus(true);
            }
        }
        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
        if self.wayland && self.options.transparent {
            self.sync_window_backdrop(false);
        }
        // The first frame, now, so the window comes on screen with it instead of empty for a
        // frame or two. AppKit has ordered the window in, but it reaches the screen with this
        // turn's Core Animation commit, so nothing reports it visible yet.
        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut drew = false;
        #[cfg(target_os = "macos")]
        if visible && !self.closing_at_creation() && !self.life.finished() && !event_loop.exiting()
            && self.win.as_ref().is_some_and(|w| w.native.panel.is_none() && w.window.is_minimized() != Some(true))
        {
            let presents = self.meter.totals().presents;
            self.ime_waits = true;
            self.pacing_waits = self.win.as_ref().is_some_and(|w| w.native.pacing.is_none());
            let opened_with = self.app.rt().titlebar_set();
            self.redraw();
            // The view's first run may set the titlebar (`Cx::set_titlebar`, `Cx::titlebar_height`):
            // the traffic lights move and the view's inset with them. The shell would do that
            // after this turn, but while AppKit launches the app the next frame is 50,000 µs
            // away and the first one would stand on screen with the lights where `App::chrome`
            // put them. So the frame is drawn again before either reaches the screen: at once,
            // as a frame for a new size is (the frame pacing would put a plain redraw off).
            // A view that set the titlebar the window opened with (the app gave `App::titlebar`
            // the one its view sets) moved nothing: that frame is drawn once.
            if crate::platform::macos::launching() && self.app.rt_mut().take_titlebar_changed()
                && self.app.rt().titlebar_set().changes(opened_with, self.titlebar)
            {
                if let Some(w) = &self.win { sync_chrome_core(self.app.rt_mut(), w, self.chrome, self.titlebar); }
                if self.app.rt().stale() {
                    self.draw(true);
                    if let Some(l) = self.win.as_mut() && !crate::platform::macos::in_live_resize(&l.window) { l.set_live_resize(false); }
                }
            }
            self.ime_waits = false;
            self.pacing_waits = false;
            drew = self.meter.totals().presents > presents;
            if drew { crate::platform::macos::flush_while_launching(); }
            // The text input the first frame left out, now that the frame is on its way.
            if let Some(l) = self.win.as_ref() {
                crate::input::host_events::sync_ime(&l.window, self.app.rt_mut(), &mut self.ime, l.window.has_focus());
                static FIRST_IME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                crate::marks::mark_once(&FIRST_IME, "frame.first.ime");
            }
            self.shell(event_loop);
        }
        // The launch's menu bar, which waited for that frame: winit's default menu, the
        // standard items, then this window's own.
        #[cfg(target_os = "macos")]
        {
            if crate::native_menu::bar_ready() && visible && let Some(w) = &self.win { crate::native_menu::list_window(&w.window); }
            self.menus.drain();
            // The display link that waited for the first frame, or for a window not drawn here.
            if let Some(w) = self.win.as_mut() && w.native.pacing.is_none() {
                w.native.pacing = crate::platform::display_link::DisplayLink::new(&w.window, self.frame_wake.clone())
                    .map(|p| p.with_ambient_period(self.ambient_period));
            }
        }
        if !drew && (visible || launcher) && let Some(w) = &self.win {
            w.request_redraw();
        }
        Ok(())
    }
}
