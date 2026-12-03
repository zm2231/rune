//! Creating the native window: its attributes, frame, surface and GPU, accessibility adapter
//! and platform pieces, and the first frame it comes on screen with.

use std::sync::Arc;

use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use super::Host;
use super::open_gpu::{Opening, Unbuilt};
use crate::render::{Gpu, Renderer, SurfaceSetupError, format_window_setup_error};
#[cfg(target_os = "windows")]
use crate::window::chrome;
use crate::window::chrome::{frame_chrome, place_chrome};
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
use crate::window::chrome::float_on_open;
#[cfg(target_os = "macos")]
use crate::window::chrome::{mac, uses_drag_regions};
use crate::window::state::apply_create_plan;
#[cfg(target_os = "windows")]
use crate::window::surface::{native, win};
#[cfg(target_os = "windows")]
use crate::window::surface::configure;
use crate::window::surface::{
    BackoffEvent, SurfaceStep, SURFACE_TRIES, configure_checked, drawable_size, max_surface_dim,
    rebuild_renderer_core, surface_config,
};
#[cfg(target_os = "windows")]
use crate::window::win32::{cpu_frame, handover};
use crate::window::WakeEvent;

impl Host {
    #[cfg_attr(not(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))), allow(unused_variables))]
    pub(in crate::window) fn try_create(&mut self, event_loop: &ActiveEventLoop, token: Option<String>, focus: bool) -> Result<(), String> {
        if self.poll_gpu_loss() {
            return Err(self.terminal_loss.reason().unwrap_or_else(|| "the GPU device was lost".into()));
        }
        // A released window reopens at the height its content reached while it was gone.
        crate::marks::mark("window.create");
        let built = self.shown && self.build_for_show();
        let size = self.args.size.unwrap_or(self.geometry.size);
        let launcher = self.launcher();
        let visible = !launcher && (self.started || self.options.visible);
        let effective_theme = crate::window::window_theme_for_platform(
            self.color_scheme,
            crate::window::app_color_scheme(),
            cfg!(target_os = "macos"),
        );
        #[allow(unused_mut)]
        let mut attrs = self.options.attributes_with_theme(
            self.app.rt().host.window_title.current().unwrap_or(self.geometry.title),
            size,
            self.geometry.min_size,
            visible,
            effective_theme,
        ).with_active(focus);
        #[cfg(target_os = "macos")]
        if self.macos_window.nonactivating_panel { attrs = attrs.with_visible(false).with_active(false); }
        let panel = cfg!(target_os = "macos") && self.macos_window.nonactivating_panel;
        let plan = self.reopen.create_plan(self.options.resizable, panel);
        #[cfg(target_os = "windows")]
        let open_as = plan.open_as;
        attrs = apply_create_plan(attrs, plan, cfg!(target_os = "windows"));
        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
        {
            if let Some(id) = crate::tooling::app_id() {
                attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, id, id);
                attrs = winit::platform::x11::WindowAttributesExtX11::with_name(attrs, id, id);
            }
            attrs = crate::platform::app_icon::with_icon(attrs);
            if self.float_on_open { attrs = float_on_open::fixed(attrs, &self.options, size); }
            if let Some(token) = token {
                let token = winit::window::ActivationToken::from_raw(token);
                attrs = winit::platform::startup_notify::WindowAttributesExtStartupNotify::with_activation_token(attrs, token);
            }
        }
        // Where the Wayland compositor draws no frame, a titlebar's window opens without winit's
        // own, so its grey bar never shows above the app's: Rune draws the caption buttons and
        // the resize edges (`titlebar::linux`).
        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
        if self.titlebar.is_some() && crate::titlebar::linux::choose(event_loop) { attrs = attrs.with_decorations(false); }
        let chrome = frame_chrome(self.chrome, self.titlebar, self.app.rt().titlebar_set());
        #[cfg(target_os = "macos")]
        let attrs = self.macos_window.apply_attributes(attrs, self.options.borderless, chrome.full_size_content);
        // Windows opens it hidden, then shows it cloaked until its first frame lands
        // (`Cloak`), so it never comes on screen empty. The show doesn't activate it: the cloak
        // does as it lifts, so the text services' start-up follows the frame.
        #[cfg(target_os = "windows")]
        let focus = focus && !self.no_activate();
        #[cfg(target_os = "windows")]
        let attrs = self.windows_window.apply_attributes(crate::platform::app_icon::with_icon(winit::platform::windows::WindowAttributesExtWindows::with_drag_and_drop(attrs.with_visible(false).with_active(false), false)));
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
        crate::window::displays::track(&window);
        self.applied_theme = effective_theme;
        crate::marks::mark("window.native");
        // Before first show or CPU paint so no capture sees a frame and no taskbar button flashes.
        #[cfg(target_os = "windows")]
        crate::platform::win32::configure_window(&window, &self.windows_window, self.exclude_from_capture);
        #[cfg(target_os = "windows")]
        crate::platform::win32::follow_suggested_rect(&window);
        #[cfg(target_os = "windows")]
        self.register_resize_sync(&window);
        #[cfg(target_os = "windows")]
        crate::platform::win32::press_point::install(&window);
        #[cfg(target_os = "windows")]
        crate::platform::win32::dark_mode::install_theme_refresh(&window);
        // Before it shows, so the title bar never appears.
        #[cfg(target_os = "windows")]
        let frame = self.titlebar.map(|t| self.app.rt().titlebar_set().over(t))
            .and_then(|t| crate::platform::win32::CustomFrame::install(&window, t.height(), t.has_controls()));
        crate::marks::mark("window.frame_installed");
        #[cfg(target_os = "windows")]
        let cloak = crate::platform::win32::Cloak::default();
        // Its first frame on the CPU renderer, painted before it shows (`cpu_frame`).
        #[cfg(target_os = "windows")]
        let cpu_first = visible && !launcher && !self.is_terminal_gpu_policy() && cpu_frame::opens_on_cpu(self);
        #[cfg(target_os = "windows")]
        if visible && !cpu_first {
            // Unfocused (`App::open_inactive` or `WindowsWindowOptions::no_activate`), it never activates.
            cloak.hold(&window, crate::time::now() + win::READY_FALLBACK, focus);
            window.set_visible(true);
            chrome::open_as(&window, open_as);
            if open_as != crate::windows::OpenAs::Normal {
                crate::platform::win32::apply_window_styles(&window, &self.windows_window);
            }
        }
        crate::marks::mark("window.framed");
        // First, before anything observes the view (macOS) or an assistive client asks. On Windows,
        // with no screen reader running, UI Automation's adapter (about 7,500 µs) waits for the
        // loop's first idle turn after the first frame: it subclasses the window, which works at
        // any time (`a11y_after_frame`).
        #[cfg(target_os = "windows")]
        let a11y_start = if crate::platform::win32::screen_reader() { native::A11yStart::Made } else { native::A11yStart::AfterFirstFrame };
        #[cfg(target_os = "windows")]
        let a11y = if a11y_start == native::A11yStart::Made { self.a11y_adapter(&window) } else { None };
        #[cfg(not(target_os = "windows"))]
        let a11y = self.a11y_adapter(&window);
        #[cfg(target_os = "macos")]
        crate::native_menu::adopt_standard_view();
        #[cfg(target_os = "macos")]
        let mac_opts = self
            .macos_window
            .with_portable_exclude(self.exclude_from_capture)
            .with_runtime_document(
                self.app.rt().host.represented_file.current(),
                self.app.rt().host.document_edited.current(),
            );
        #[cfg(target_os = "macos")]
        let panel = if mac_opts.nonactivating_panel {
            Some(crate::platform::macos::Panel::adopt_window(&window, size, &mac_opts).ok_or("could not create nonactivating panel")?)
        } else { None };
        #[cfg(target_os = "macos")]
        if let Some(panel) = &panel {
            if self.color_scheme != crate::ColorScheme::System {
                panel.set_color_scheme(self.color_scheme);
            }
        } else {
            crate::platform::macos::configure_window(&window, &mac_opts);
        }
        #[cfg(target_os = "macos")]
        {
            let rt = self.app.rt_mut();
            rt.host.represented_file.mark_applied();
            rt.host.document_edited.mark_applied();
            if let Some(Some(activity)) = rt.host.activity.current() { crate::handoff::macos::advertise(&window, Some(activity)); }
            rt.host.activity.mark_applied();
        }
        #[cfg(target_os = "macos")]
        let drop_target = crate::platform::macos::drop::install(&window);
        if self.options.click_through {
            if let Err(error) = window.set_cursor_hittest(false) {
                eprintln!("click-through unavailable for {}: {error}", self.native_handle.key());
            }
            #[cfg(target_os = "windows")]
            crate::platform::win32::apply_window_styles(&window, &self.windows_window);
        }
        window.set_ime_allowed(false);
        self.ime.clear();
        self.app.rt_mut().edit.ime_reset = true;
        #[cfg(target_os = "macos")]
        if uses_drag_regions(chrome, self.options.borderless, false) {
            mac::own_window_dragging(&window);
        }
        #[cfg(target_os = "macos")]
        if let Some(t) = self.titlebar.map(|t| self.app.rt().titlebar_set().over(t)) {
            crate::platform::macos::traffic_lights::set_hidden(&window, !t.has_controls());
        }
        self.app.rt_mut().set_titlebar_inset(place_chrome(&window, chrome));
        #[cfg(target_os = "macos")]
        {
            let rt = self.app.rt_mut();
            rt.double_click_interval = mac::double_click_interval();
            rt.set_native_help(true);
        }
        #[cfg(windows)]
        #[allow(unsafe_code)]
        {
            // SAFETY: `GetDoubleClickTime` takes no arguments and reads the system setting.
            let ms = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
            let rt = self.app.rt_mut();
            rt.double_click_interval = f64::from(ms) / 1000.0;
            // A tooltip control's initial delay is the double-click time.
            rt.help_delay = rt.double_click_interval;
        }
        #[cfg(target_os = "linux")]
        {
            self.app.rt_mut().double_click_interval = crate::platform::preferences::double_click_interval();
        }
        #[cfg(target_os = "windows")]
        if cpu_first { return self.open_on_cpu(event_loop, window, a11y, a11y_start, frame, cloak, focus, open_as, built); }
        // Linux: its first frame on the CPU renderer too, sent before any GPU is made
        // (`linux::cpu_frame`); a display that takes no CPU frames gives the window back.
        #[cfg(target_os = "linux")]
        let (window, a11y) = if visible && !self.is_terminal_gpu_policy() && crate::window::linux::cpu_frame::opens_on_cpu(self) {
            match self.open_on_cpu(event_loop, window, a11y, built) {
                Ok(()) => return Ok(()),
                Err(back) => back,
            }
        } else { (window, a11y) };
        #[cfg(target_os = "windows")]
        let made = self.build_gpu(&window, launcher);
        #[cfg(target_os = "linux")]
        let made = self.build_gpu(&window, visible);
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        let made = self.build_gpu(&window);
        let gpu_built = match made {
            Ok(gpu_built) => gpu_built,
            Err(Unbuilt::Failed(error)) => return Err(error),
            #[cfg(target_os = "linux")]
            Err(Unbuilt::CpuFallback(err)) => {
                if self.open_on_cpu_fallback(event_loop, window, a11y, built).is_ok() {
                    crate::marks::mark("cpu_first.transparent_fallback");
                    return Ok(());
                }
                return Err(format_window_setup_error(err));
            }
        };
        let opening = Opening {
            window,
            a11y,
            built,
            launcher,
            visible,
            #[cfg(target_os = "macos")]
            focus,
            #[cfg(target_os = "macos")]
            panel,
            #[cfg(target_os = "macos")]
            drop_target,
            #[cfg(target_os = "windows")]
            a11y_start,
            #[cfg(target_os = "windows")]
            frame,
            #[cfg(target_os = "windows")]
            cloak,
        };
        self.attach_gpu(event_loop, opening, gpu_built)
    }

    /// UI Automation's (or the platform's) accessibility adapter for the window.
    pub(in crate::window) fn a11y_adapter(&self, window: &Window) -> Option<crate::a11y::Adapter> {
        let handle = self.native_handle.clone();
        crate::a11y::Adapter::new(window, Arc::new(move || handle.send(WakeEvent::A11y)))
    }

    /// Whether the window opened without its accessibility adapter and its first frame is up.
    #[cfg(target_os = "windows")]
    pub(in crate::window) fn a11y_owed(&self) -> bool {
        self.win.as_ref().is_some_and(|w| w.native.a11y_start == native::A11yStart::AfterFirstFrame && w.first_frame.ready())
    }

    /// Windows: the accessibility adapter a window opened without, in a turn after its first
    /// frame (`post_frame`); assistive clients hear the window's content change so they ask again.
    #[cfg(target_os = "windows")]
    pub(in crate::window) fn a11y_after_frame(&mut self) {
        if !self.a11y_owed() { return; }
        let Some(w) = self.win.as_ref() else { return };
        let adapter = self.a11y_adapter(&w.window);
        crate::marks::mark("window.a11y");
        let Some(w) = self.win.as_mut() else { return };
        w.native.a11y_start = native::A11yStart::Made;
        w.a11y = adapter;
        if let Some(a) = &w.a11y { a.notify_structure(); }
    }

    /// Replaces the window's surface and the device it draws with, keeping the window, its size
    /// and its place. A lost GPU configures nothing, and under it wgpu drops the error
    /// `Surface::configure` returns without recording the surface's error sink: the surface has
    /// no presentation, and its next `get_current_texture` panics ("Surface is not configured
    /// for presentation"). The same goes for a surface whose configuration a driver refused.
    /// The next frame draws with what this makes; `replace_lost_surface` gives the window up if
    /// this keeps failing.
    #[allow(unsafe_code)]
    pub(in crate::window) fn reattach(&mut self, device: NewDevice) -> Result<(), ReattachError> {
        self.assert_no_live_frame_texture();
        if self.is_terminal_gpu_policy() {
            return Err(ReattachError::other("terminal GPU loss policy refuses device replacement"));
        }
        let Some(w) = self.win.as_mut() else { return Err(ReattachError::other("there is no window to draw into")) };
        let window = w.window.clone();
        // The old surface goes before the device that made it and before the new surface is
        // made: a DX12 surface takes the window's one DirectComposition target
        // (`Dx12SwapchainKind::DxgiFromVisual`), so the replacement can only be configured once
        // the old swapchain has let go of it.
        w.alpha = None;
        // A pass made on the device that went with it draws nothing: it goes too.
        w.corners = None;
        w.presented = None;
        // Unregister any swap-chain wait before dropping the surface, even if replacement fails.
        #[cfg(target_os = "windows")]
        {
            #[cfg(feature = "windows-system-material")]
            {
                let native = &mut w.native;
                native.materials.on_device_loss(native.mode.handover_mut());
            }
            w.native.slot.reset();
            w.native.damage.reset();
            self.on_resize_sync_event(crate::window::win32::resize_sync::Event::DeviceLost);
        }
        #[cfg(all(target_os = "windows", feature = "windows-system-material"))]
        self.app.rt_mut().paint.set_windows_acrylic_materials(false);
        let Some(w) = self.win.as_mut() else { return Err(ReattachError::other("there is no window to draw into")) };
        drop(w.surface.take());
        #[cfg(target_os = "macos")]
        self.frame_presented.reset();
        let old_gpu = self.gpu.take().map(|(gpu, _)| Arc::downgrade(&gpu));
        self.app.release_compositor_gpu();
        self.app.rt_mut().images.invalidate();
        let features = self.app.compositor_features();
        let transparent = self.options.transparent;
        // A window the CPU handed to the GPU keeps its DirectComposition target: the new swap
        // chain goes on the same visual, committed once it has presented (`SurfaceMode::rebind`).
        // wgpu has the composition-visual target only on Windows.
        #[cfg(target_os = "windows")]
        let visual = w.native.mode.visual();
        let raw_size = window.inner_size();
        let prev = self.win.as_ref().map(|w| (w.config.width, w.config.height));
        let srgb_blend = self.app.rt().srgb_blend();
        let prewarm_effects = self.prewarm_effects;
        let frame_latency = crate::window::frame_latency(self.frame_latency);
        let client_frame = self.client_frame(&window);
        let make_surface = |instance: &wgpu::Instance| {
            #[cfg(target_os = "windows")]
            if let Some(visual) = visual {
                // SAFETY: the window keeps the visual's `Handover` as long as it keeps this surface.
                return unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CompositionVisual(visual)) }.map_err(|e| e.to_string());
            }
            instance.create_surface(window.clone()).map_err(|e| e.to_string())
        };
        let setup_surface = |gpu: &Gpu, surface: &wgpu::Surface<'_>, prewarmed: Option<Renderer>| {
            let size = drawable_size(prev, (raw_size.width, raw_size.height), max_surface_dim(Some(gpu)));
            let (mut config, translucent) = surface_config(surface, &gpu.adapter, size, srgb_blend)
                .ok_or_else(|| SurfaceSetupError::unsupported("the GPU adapter can't present to this window"))?;
            config.desired_maximum_frame_latency = frame_latency;
            if transparent || client_frame {
                config.alpha_mode = alpha_mode(transparent, client_frame, translucent);
            }
            configure_checked(surface, gpu, &config)
                .map_err(|error| SurfaceSetupError::from_configure("the new GPU surface refused its configuration", error))?;
            let target_format = if srgb_blend { config.format.remove_srgb_suffix() } else { config.format };
            let mut renderer = match prewarmed {
                Some(mut renderer) => {
                    renderer.try_set_format(&gpu.device, target_format).map_err(SurfaceSetupError::from_shader)?;
                    renderer
                }
                None => Renderer::try_new_classified(&gpu.device, target_format).map_err(SurfaceSetupError::from_shader)?,
            };
            renderer.attach_gpu(gpu);
            renderer.set_srgb_blend(srgb_blend);
            renderer.set_prewarm_effects(prewarm_effects);
            Ok((config, renderer))
        };
        let (gpu, surface, (config, mut renderer)) = match device {
            NewDevice::Pick(crate::gpu::fallback::GpuMode::Hardware) => Gpu::for_surface_setup(
                features,
                transparent,
                make_surface,
                setup_surface,
            )
            .map(|(gpu, surface, made)| (Arc::new(gpu), surface, made))
            .map_err(|e| ReattachError::other(format_window_setup_error(e)))?,
            NewDevice::Pick(crate::gpu::fallback::GpuMode::Software) => Gpu::for_surface_setup_software(
                features,
                make_surface,
                setup_surface,
            )
            .map(|(gpu, surface, made)| (Arc::new(gpu), surface, made))
            .map_err(|e| ReattachError {
                no_software: super::gpu_loss::software_missing(e.kind, old_gpu.as_ref().is_some_and(|old| old.strong_count() > 0)),
                message: format_window_setup_error(e),
            })?,
            #[cfg(target_os = "linux")]
            NewDevice::Shared(gpu, renderer) => {
                let surface = make_surface(&gpu.instance).map_err(ReattachError::other)?;
                let made = setup_surface(&gpu, &surface, Some(*renderer)).map_err(|e| ReattachError::other(format_window_setup_error(e)))?;
                (gpu, surface, made)
            }
        };
        // A surface that fell back to opaque draws an opaque window, as the first one did.
        self.app.rt_mut().transparent = transparent && config.alpha_mode != wgpu::CompositeAlphaMode::Opaque;
        let target_format = if srgb_blend { config.format.remove_srgb_suffix() } else { config.format };
        rebuild_renderer_core(&gpu.device, &mut renderer, target_format, self.app.rt_mut());
        let alpha = alpha_pass(&gpu, transparent, &config, target_format);
        #[cfg(target_os = "macos")]
        crate::platform::macos::pin_contents_top_left(&surface, self.macos_window.color_space);
        // The new surface reports presents where the old one did, to the log the window kept
        // (`try_create`): the shadow built on that log keeps re-sampling.
        #[cfg(target_os = "macos")]
        let present = self.win.as_ref()
            .and_then(|w| w.native.present_log.clone())
            .and_then(|log| crate::frame::present_time::metal::LayerHook::attach(&surface, log));
        let Some(w) = self.win.as_mut() else { return Err(ReattachError::other("the window closed while it made a new surface")) };
        w.surface = Some(surface);
        w.config = config;
        w.surface_ok = true;
        w.alpha = alpha;
        #[cfg(target_os = "windows")]
        { w.native.slot.reset(); w.native.damage.reset(); }
        #[cfg(target_os = "windows")]
        w.native.mode.rebind();
        #[cfg(target_os = "macos")]
        {
            w.native.present = present;
            w.native.prime.stop();
        }
        self.gpu_pool.borrow_mut().add(&gpu);
        crate::render::surface_gpu(&gpu);
        self.gpu = Some((gpu, renderer));
        self.sync_window_backdrop(true);
        Ok(())
    }

    /// Makes a handed-over window's swap chain again with premultiplied alpha (a playing clip's
    /// own layer shows under the UI, `video_layer`) or opaque (none does): a new surface on the
    /// same visual, committed once its first frame has presented (`SurfaceMode::rebind`), as for
    /// a lost device. Premultiplied costs DWM a blend of every region the UI presents, so it lasts
    /// only while a layer shows. Ok(false) when there's nothing to do.
    #[cfg(target_os = "windows")]
    #[allow(unsafe_code)]
    pub(in crate::window) fn rebind_alpha(&mut self, premultiplied: bool) -> Result<bool, String> {
        let Some((gpu, _)) = self.gpu.as_ref() else { return Ok(false) };
        let Some(w) = self.win.as_mut() else { return Ok(false) };
        let Some(visual) = w.native.mode.visual() else { return Ok(false) };
        if self.options.transparent || matches!(w.native.mode, handover::SurfaceMode::Rebinding { .. }) {
            return Ok(false);
        }
        let alpha = if premultiplied { wgpu::CompositeAlphaMode::PreMultiplied } else { wgpu::CompositeAlphaMode::Opaque };
        if w.config.alpha_mode == alpha {
            return Ok(false);
        }
        if premultiplied && w.surface.as_ref().is_none_or(|s| crate::render::translucency::mode(s, &gpu.adapter) != Some(alpha)) {
            return Err("this adapter can't composite a premultiplied swap chain".into());
        }
        // The old surface goes first: a DX12 surface takes the visual's content, and the
        // committed tree keeps showing its last frame until the new one commits.
        w.native.slot.reset();
        w.native.damage.reset();
        drop(w.surface.take());
        // SAFETY: the window keeps the visual's `Handover` as long as it keeps this surface.
        let surface = unsafe { gpu.instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CompositionVisual(visual)) }.map_err(|e| e.to_string())?;
        let mut config = w.config.clone();
        config.alpha_mode = alpha;
        configure(&surface, gpu, &config)?;
        w.surface = Some(surface);
        w.config = config;
        w.surface_ok = true;
        w.presented = None;
        w.native.slot.reset();
        w.native.damage.reset();
        w.native.mode.rebind();
        Ok(true)
    }

    /// Replaces the window's surface and device when either can't draw a frame: a device that is
    /// gone, or a surface whose last configuration failed (`Win::surface_ok`). Follows Chromium's
    /// repeated-loss policy via `SurfaceRetries` (`rune_gpu::fallback::LossState`): up to
    /// `SURFACE_TRIES` (3) losses per mode with one forgiven per 5 minutes (a single healthy frame
    /// does not reset the count), switching an automatic pick from hardware to software (WARP /
    /// `DeviceType::Cpu`) before giving up after 3 software losses. A pinned adapter
    /// (`WGPU_ADAPTER_NAME`) or a platform without a software adapter gives up immediately.
    ///
    /// Giving the window up (`give_up_surface`) gives back its device and surface and records why
    /// (`AppHandle::window_error`); a `keep_running` app can open it again, any other window
    /// closes. False when there is nothing to draw with this frame.
    pub(in crate::window) fn replace_lost_surface(&mut self) -> bool {
        let lost = self.gpu.as_ref().is_none_or(|(gpu, _)| gpu.is_lost());
        let surface_missing = self.win.as_ref().is_some_and(|w| !w.surface_ok || w.surface.is_none());
        match super::gpu_loss::decide_lost_surface(
            if self.is_terminal_gpu_policy() { crate::GpuLossPolicy::Terminal } else { crate::GpuLossPolicy::Recover },
            self.gpu_loss_failed(),
            lost,
            surface_missing,
        ) {
            super::gpu_loss::LostSurfaceAction::Healthy => return true,
            super::gpu_loss::LostSurfaceAction::LatchTerminal => {
                if !self.poll_gpu_loss() {
                    self.latch_loss_latch(crate::render::loss_latch::GpuFailureKind::DeviceLost, "the GPU device was lost");
                }
                return false;
            }
            super::gpu_loss::LostSurfaceAction::RecreateSurfaceSameDevice => {
                return self.recreate_surface_same_device();
            }
            super::gpu_loss::LostSurfaceAction::Recover => {}
        }
        let now = crate::time::now();
        let policy = Gpu::env_fallback_policy();
        let software_available = crate::gpu::fallback::software_fallback_available();
        let Some(step) = self.win.as_mut().map(|w| w.surface_retries.attempt(now, policy, software_available)) else { return false };
        let mode = match step {
            SurfaceStep::Replace { mode, switched_to_software } => {
                if switched_to_software {
                    eprintln!(
                        "rune: the GPU device was lost {SURFACE_TRIES} times within {} minutes; falling back to the software adapter",
                        crate::gpu::fallback::FORGIVE_LOSS.as_secs() / 60,
                    );
                }
                mode
            }
            SurfaceStep::GiveUp => {
                return self.give_up_surface(format!("the window's GPU surface was lost {SURFACE_TRIES} times; giving up"));
            }
        };
        match self.reattach(NewDevice::Pick(mode)) {
            Ok(()) => {
                let on_software = self.gpu.as_ref().is_some_and(|(gpu, _)| gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu);
                if let Some(w) = self.win.as_mut() {
                    w.backoff_step(BackoffEvent::Lapsed);
                    if on_software { w.surface_retries.note_software(); }
                }
                true
            }
            Err(err) => {
                if err.no_software {
                    if let Some(w) = self.win.as_mut() { w.surface_retries.note_no_software(); }
                    return self.give_up_surface(format!(
                        "the window's GPU surface was lost {SURFACE_TRIES} times and no software adapter is available: {}",
                        err.message
                    ));
                }
                if let Some(w) = self.win.as_mut() { w.surface_retries.note_replace_failed(now); }
                match self.win.as_ref().and_then(|w| w.surface_retries.retry(now, policy, software_available)) {
                    Some(at) => {
                        eprintln!("rune: could not replace the window's GPU surface, trying again: {}", err.message);
                        if let Some(w) = self.win.as_mut() {
                            w.surface_ok = false;
                            w.backoff_step(BackoffEvent::At(at));
                        }
                        false
                    }
                    None => self.give_up_surface(format!("the window's GPU surface could not be replaced: {}", err.message)),
                }
            }
        }
    }

    /// Gives up the window and the device and surface it drew with, as `hide` does for an app
    /// that releases its GPU when closed: it leaves the screen as `hide` leaves it, stops input
    /// and hides the native window (`stop_showing`, `wind_down`), then the window, device and
    /// surface go. A `keep_running` app sees `window_error` and can `open` the window again; any
    /// other window closes (`Life::give_up`).
    pub(in crate::window) fn give_up_surface(&mut self, reason: String) -> bool {
        self.assert_no_live_frame_texture();
        eprintln!("rune: {reason}");
        self.record_live_window_state();
        self.stop_showing();
        self.wind_down();
        if self.life.give_up(self.keep_running) { self.close_hook(); }
        self.release();
        self.idle = true;
        self.shared.set_window_error(Some(reason));
        false
    }
}

/// The surface alpha mode for a window that asked for `transparent`, and/or has a client-side frame
/// whose corner arcs the content fades out of, given the modes the surface `supports` (the first
/// that composites translucent pixels, or none).
///
/// An app that asked for a translucent window takes whatever the surface offers, straight alpha
/// included: that is the mode it had before the frame existed, and Metal offers only
/// `PostMultiplied`, which `alpha_pass` converts. A window that only needs its corner pixels
/// transparent takes `PreMultiplied` alone, the one mode the in-place fade can scale, and is
/// `Opaque` — square corners — when the surface has nothing else.
pub(crate) fn alpha_mode(
    transparent: bool,
    client_frame: bool,
    supports: Option<wgpu::CompositeAlphaMode>,
) -> wgpu::CompositeAlphaMode {
    if transparent {
        return supports.unwrap_or(wgpu::CompositeAlphaMode::Opaque);
    }
    if !client_frame {
        return wgpu::CompositeAlphaMode::Opaque;
    }
    match supports {
        Some(wgpu::CompositeAlphaMode::PreMultiplied) => wgpu::CompositeAlphaMode::PreMultiplied,
        _ => wgpu::CompositeAlphaMode::Opaque,
    }
}

pub(in crate::window) enum NewDevice {
    Pick(crate::gpu::fallback::GpuMode),
    #[cfg(target_os = "linux")]
    Shared(Arc<Gpu>, Box<Renderer>),
}

pub(in crate::window) struct ReattachError {
    pub(in crate::window) message: String,
    no_software: bool,
}

impl ReattachError {
    fn other(message: impl Into<String>) -> Self {
        Self { message: message.into(), no_software: false }
    }
}

/// The pass that turns premultiplied pixels into straight alpha for a `PostMultiplied` surface on
/// a backend that composites premultiplied pixels (all but Metal).
pub(super) fn alpha_pass(gpu: &Gpu, transparent: bool, config: &wgpu::SurfaceConfiguration, format: wgpu::TextureFormat)
    -> Option<crate::render::surface_alpha::AlphaSurface> {
    (transparent && config.alpha_mode == wgpu::CompositeAlphaMode::PostMultiplied
        && gpu.adapter.get_info().backend != wgpu::Backend::Metal)
        .then(|| crate::render::surface_alpha::AlphaSurface::new(&gpu.device, format, (config.width, config.height)))
}
