use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;

use crate::render::Renderer;
use crate::render::warmup::Ahead;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

static BUILDING: Mutex<Option<JoinHandle<Option<Ahead>>>> = Mutex::new(None);

fn building() -> MutexGuard<'static, Option<JoinHandle<Option<Ahead>>>> {
    BUILDING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let priority = crate::platform::thread_priority::current();
        let thread = std::thread::Builder::new().name("rune-embed-prewarm".into()).spawn(move || {
            crate::platform::thread_priority::adopt(priority);
            objc2::rc::autoreleasepool(|_| {
                crate::marks::mark("embed.prewarm.begin");
                let ahead = super::shared_gpu().ok().and_then(|gpu| Ahead::build(&gpu.device, FORMAT));
                crate::marks::mark("embed.prewarm.ready");
                ahead
            })
        });
        *building() = thread.ok();
    });
}

pub(super) fn take(format: wgpu::TextureFormat) -> Option<Renderer> {
    let thread = building().take()?;
    thread.join().ok().flatten().filter(|ahead| ahead.format() == format).map(Ahead::into_renderer)
}
