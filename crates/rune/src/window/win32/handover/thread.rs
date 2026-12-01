use std::sync::{Arc, Mutex};

use super::{HandoverDevice, PrepareOutcome, Prepared, handover_device, should_defer_prepared_adapter, warm_frame};
use crate::gpu::fallback::Policy;
use crate::platform::win32::dcomp_handover::Handover;
use crate::render::gpu::pool::{Coming, Making};
use crate::render::{Gpu, Renderer, SurfaceSetupError, format_window_setup_error, with_wine_hwnd_hint};
use crate::window::surface::{configure_window_checked, drawable_size, max_surface_dim, surface_config};

/// Creates a plain HWND `wgpu::Surface` from a raw Win32 `hwnd` on a `DxgiFromHwnd` instance.
#[allow(unsafe_code)]
fn create_hwnd_surface(instance: &wgpu::Instance, hwnd: isize) -> Result<wgpu::Surface<'static>, String> {
    let hwnd = std::num::NonZeroIsize::new(hwnd).ok_or_else(|| "window handle is null".to_owned())?;
    let raw_window_handle = winit::raw_window_handle::RawWindowHandle::Win32(
        winit::raw_window_handle::Win32WindowHandle::new(hwnd),
    );
    let raw_display_handle = winit::raw_window_handle::RawDisplayHandle::Windows(
        winit::raw_window_handle::WindowsDisplayHandle::new(),
    );
    // SAFETY: `hwnd` is a live window of this process, and `Win` drops its `wgpu::Surface` before
    // dropping the native `winit::window::Window`.
    unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(raw_display_handle),
            raw_window_handle,
        })
    }
    .map_err(|e| e.to_string())
}

/// On the GPU thread: the device (the one `warm_gpu` made, if it did), the renderer, the
/// uncommitted DirectComposition visual (when DirectComposition is active) and a swap chain
/// configured for `size`.
enum SetupOutcome {
    Ready(Box<(wgpu::SurfaceConfiguration, Renderer)>),
    SoftwareDeferred,
}

/// What a hand-over job builds on (`start_gpu_with`).
pub(super) enum Share {
    /// The app's live device (`handover_device`).
    Live(Arc<Gpu>),
    /// The device another window's hand-over job is making, once it has, if it may be shared.
    Coming(Arc<Coming>),
    /// A device of its own, which jobs started meanwhile may wait for.
    Own(Making),
}

/// Whether a hand-over job builds on `gpu`, the app's device (`handover_device`), logging why.
pub(super) fn share_on(policy: Policy, gpu: &Gpu, features: wgpu::Features, has_hardware: impl FnOnce() -> Option<bool>, hwnd: usize) -> HandoverDevice {
    let software = gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu;
    let has_features = gpu.device.features().contains(features & gpu.adapter.features());
    let device = handover_device(policy, true, has_features, software, has_hardware);
    crate::platform::win32::gpu_step(|| hwnd, || format!(
        "hand-over device: {device:?}, {policy:?}, app's device {} software, wanted {features:?}, its adapter lacks {:?}, the device lacks {:?}",
        if software { "is" } else { "isn't" },
        features - gpu.adapter.features(),
        features - gpu.device.features(),
    ));
    device
}

/// Makes what `start_gpu_with` hands over to, on `shared` (the app's device, `handover_device`)
/// or on a device of its own, which `making` settles with once a surface is on it.
#[allow(unsafe_code)]
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare(hwnd: isize, size: (u32, u32), srgb: bool, features: wgpu::Features, latest: &Mutex<Vec<crate::render::Instance>>, defer_software: bool, shared: Option<Arc<Gpu>>, making: Option<&Making>) -> PrepareOutcome {
    let step = |what: &str| crate::platform::win32::gpu_step(|| hwnd as usize, || format!("hand-over thread: {what}"));
    let handover = match Gpu::dx12_swapchain_kind() {
        wgpu::Dx12SwapchainKind::DxgiFromHwnd => None,
        wgpu::Dx12SwapchainKind::DxgiFromVisual => match Handover::new(hwnd).map_err(with_wine_hwnd_hint) {
            Ok(h) => Some(h),
            Err(error) => return PrepareOutcome::Failed(error),
        },
    };
    step("visual made");
    let make_surface = |instance: &wgpu::Instance| match &handover {
        Some(handover) => {
            // SAFETY: the visual stays alive while the surface does: the surface takes its own
            // reference to it, and the window keeps the `Handover` as long as it keeps the surface.
            unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CompositionVisual(handover.visual())) }
                .map_err(|e| e.to_string())
        }
        None => create_hwnd_surface(instance, hwnd),
    };
    let setup = |gpu: &Gpu, surface: &wgpu::Surface<'static>, prewarmed: Option<Renderer>| {
        // Belt-and-suspenders: if an automatic idle handover on a non-D3D12 virtual adapter
        // fell through to a software GPU (WARP), stop before configuring any swap chain or
        // compiling shaders.
        if should_defer_prepared_adapter(defer_software, gpu.adapter.get_info().device_type) {
            return Ok(SetupOutcome::SoftwareDeferred);
        }
        let size = drawable_size(None, size, max_surface_dim(Some(gpu)));
        let (config, _) = surface_config(surface, &gpu.adapter, size, srgb)
            .ok_or_else(|| SurfaceSetupError::unsupported("the GPU can't present to this window"))?;
        step("configures the swap chain");
        configure_window_checked(surface, gpu, &config, Some(hwnd as usize)).map_err(|error| SurfaceSetupError::from_configure("", error))?;
        step("swap chain configured");
        let target_format = if srgb { config.format.remove_srgb_suffix() } else { config.format };
        let mut renderer = match prewarmed {
            Some(mut renderer) => {
                renderer.try_set_format(&gpu.device, target_format).map_err(SurfaceSetupError::from_shader)?;
                renderer
            }
            None => Renderer::try_new_classified(&gpu.device, target_format).map_err(SurfaceSetupError::from_shader)?,
        };
        renderer.attach_gpu(gpu);
        step("renderer made");
        Ok(SetupOutcome::Ready(Box::new((config, renderer))))
    };
    let on_shared = shared.is_some();
    let setup = match shared {
        Some(gpu) => make_surface(&gpu.instance)
            .map_err(|message| SurfaceSetupError { kind: rune_gpu::fallback::Failure::SurfaceCreate, message })
            .and_then(|surface| setup(&gpu, &surface, None).map(|outcome| (gpu, surface, outcome)))
            .map_err(format_window_setup_error),
        None => Gpu::for_surface_setup(features, false, make_surface, setup)
            .map(|(gpu, surface, outcome)| (Arc::new(gpu), surface, outcome))
            .map_err(format_window_setup_error),
    };
    let (gpu, surface, outcome) = match setup {
        Ok(res) => res,
        Err(error) => return PrepareOutcome::Failed(error),
    };
    crate::platform::win32::gpu_device(|| hwnd as usize, if on_shared { "hand-over on the app's device" } else { "hand-over on its own device" }, &gpu.adapter);
    let (config, mut renderer) = match outcome {
        SetupOutcome::Ready(ready) => *ready,
        SetupOutcome::SoftwareDeferred => {
            crate::platform::win32::gpu_step(|| hwnd as usize, || "hand-over: a software adapter, deferred".to_owned());
            drop((surface, gpu, handover));
            return PrepareOutcome::SoftwareDeferred;
        }
    };
    if let Some(making) = making { making.made(&gpu); }
    let target_format = if srgb { config.format.remove_srgb_suffix() } else { config.format };
    let instances = std::mem::take(&mut *latest.lock().unwrap_or_else(|e| e.into_inner()));
    warm_frame(&gpu, &mut renderer, target_format, srgb, (config.width, config.height), &instances);
    crate::marks::mark("gpu.window.warmed");
    step("warm frame drawn, reports ready");
    PrepareOutcome::Ready(Box::new(Prepared { gpu, renderer, surface, config, handover }))
}

/// `crate::warm_gpu_cache` on Windows: a window that is never shown, the GPU thread's own
/// `prepare` on it with no frame to draw, and the pinned pipelines waited for.
#[allow(unsafe_code)]
pub(crate) fn warm_gpu_cache() -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a window of the system's own class with no parent, menu or data; never shown.
    let hwnd = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 1280, 800, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) };
    if hwnd.is_null() { return Err("no window could be made to warm the GPU on".into()); }
    // What a window's hand-over makes: the device, the frame and fill pipelines for its swap
    // chain's format, then (started by the warm frame's prepare) the pinned ones.
    let made = prepare(hwnd as isize, (1280, 800), true, wgpu::Features::empty(), &Mutex::new(Vec::new()), false, None, None);
    let result = match made {
        PrepareOutcome::Ready(mut prepared) => { prepared.renderer.wait_pinned(); Ok(()) }
        PrepareOutcome::SoftwareDeferred => Ok(()),
        PrepareOutcome::Failed(error) => Err(error),
    };
    // SAFETY: the window made above, on this thread; the surface on it is gone with `prepared`.
    unsafe { DestroyWindow(hwnd) };
    result
}

#[allow(unsafe_code)]
pub(super) fn lower_priority() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: this thread's pseudo-handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}
