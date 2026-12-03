use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{SurfaceMode, hwnd_id};
use crate::render::Gpu;
use crate::window::WakeEvent;
use crate::window::handle::WindowHandle;
use crate::window::host::Host;
use crate::window::surface::Win;

pub(in crate::window) fn presented(l: &mut Win, gpu: &Arc<Gpu>, handle: &WindowHandle) {
    let SurfaceMode::Rebinding { done, .. } = &mut l.native.mode else { return };
    if done.is_some() { return; }
    let (waiting, handle) = (gpu.clone(), handle.clone());
    let spawned = std::thread::Builder::new().name("rune-gpu-wait".into()).spawn(move || {
        rune_gpu::health::wait_for_queue(&waiting.device, &waiting.queue).ok();
        drop(waiting);
        handle.send(WakeEvent::GpuReady);
    });
    if let Err(error) = spawned {
        eprintln!("rune: could not wait for the GPU's frame, the next present waits again: {error}");
        l.request_redraw();
        return;
    }
    let flag = Arc::new(AtomicBool::new(false));
    let set = flag.clone();
    gpu.queue.on_submitted_work_done(move || set.store(true, Ordering::Release));
    *done = Some(flag);
    let hwnd = hwnd_id(&l.window);
    crate::platform::win32::gpu_step(|| hwnd, || "new swap chain's first frame presented, waits for the GPU".to_owned());
}

impl Host {
    pub(in crate::window) fn rebind_waits(&self) -> bool {
        self.gpu.as_ref().is_some_and(|(gpu, _)| !gpu.is_lost())
            && self.win.as_ref().is_some_and(|w| matches!(w.native.mode, SurfaceMode::Rebinding { done: Some(_), .. }))
    }

    pub(in crate::window) fn rebind_if_done(&mut self) {
        let (Some(w), Some((gpu, _))) = (self.win.as_mut(), self.gpu.as_ref()) else { return };
        let SurfaceMode::Rebinding { done, .. } = &w.native.mode else { return };
        rune_gpu::health::poll(&gpu.device, wgpu::PollType::Poll).ok();
        if gpu.is_lost() || !done.as_ref().is_some_and(|d| d.load(Ordering::Acquire)) { return; }
        let SurfaceMode::Rebinding { handover, .. } = std::mem::take(&mut w.native.mode) else { unreachable!() };
        if let Err(error) = handover.commit() { eprintln!("rune: the window's new swap chain couldn't take over: {error}"); }
        crate::platform::win32::gpu_step(|| hwnd_id(&w.window), || "new swap chain committed".to_owned());
        w.native.mode = SurfaceMode::Handed { handover };
        if let Some(finish) = w.native.cloak.presented(&w.window, crate::time::now(), None) { finish.signal(); }
        w.request_redraw();
    }
}
