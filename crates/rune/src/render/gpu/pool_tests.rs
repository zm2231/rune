use std::sync::Arc;

use super::pool::GpuPool;
use crate::render::Gpu;

fn test_gpu() -> Option<Arc<Gpu>> {
    #[cfg(all(target_os = "linux", feature = "test-gpu-noop"))]
    {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop.enable = true;
        let instance = wgpu::Instance::new(descriptor);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        return Some(Arc::new(Gpu::from_device(instance, adapter, device, queue)));
    }
    #[cfg(not(all(target_os = "linux", feature = "test-gpu-noop")))]
    {
        Gpu::test_headless_or_noop().map(Arc::new)
    }
}

fn offered(pool: &GpuPool) -> Option<Arc<Gpu>> { pool.find(|_| true) }

#[test]
fn a_device_a_live_window_draws_with_stays_offered_whichever_window_closes() {
    let (Some(first), Some(second)) = (test_gpu(), test_gpu()) else { return };
    let mut pool = GpuPool::default();
    pool.add(&first);
    pool.add(&second);
    drop(second);
    assert!(offered(&pool).is_some_and(|gpu| Arc::ptr_eq(&gpu, &first)), "the window that handed over last closed; the other's device is still offered");

    let mut pool = GpuPool::default();
    let (Some(first), Some(second)) = (test_gpu(), test_gpu()) else { return };
    pool.add(&first);
    pool.add(&second);
    drop(first);
    assert!(offered(&pool).is_some_and(|gpu| Arc::ptr_eq(&gpu, &second)));
    drop(second);
    assert!(offered(&pool).is_none(), "no surface draws with a device: none is kept alive");
}

#[test]
fn a_lost_or_failed_device_is_not_offered() {
    let (Some(first), Some(second)) = (test_gpu(), test_gpu()) else { return };
    let mut pool = GpuPool::default();
    pool.add(&first);
    pool.add(&second);
    first.mark_lost();
    assert!(offered(&pool).is_some_and(|gpu| Arc::ptr_eq(&gpu, &second)));
    pool.forget(&second);
    assert!(offered(&pool).is_none(), "a device that failed a surface isn't offered though windows still hold it");
    pool.add(&second);
    pool.add(&second);
    pool.forget(&second);
    assert!(offered(&pool).is_none(), "a device is listed once");
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[test]
fn a_device_a_hand_over_made_stays_offered_until_a_window_has_it_in_the_pool() {
    let Some(gpu) = test_gpu() else { return };
    let mut pool = GpuPool::default();
    let making = pool.making();
    let held = making.coming();
    making.made(&gpu);
    drop(making);
    let coming = pool.coming().expect("a job started before the window attaches it waits for that device");
    drop(held);
    #[cfg(target_os = "windows")]
    let came = coming.wait();
    #[cfg(target_os = "linux")]
    let came = coming.wait_unless(&|| false);
    assert!(came.is_some_and(|came| Arc::ptr_eq(&came, &gpu)), "the job builds on the device made, not one of its own");

    let failed = pool.making();
    drop(failed);
    assert!(pool.coming().is_none(), "a job that made none leaves nothing to wait for");

    let Some(lost) = test_gpu() else { return };
    let making = pool.making();
    let held = making.coming();
    making.made(&lost);
    lost.mark_lost();
    assert!(pool.coming().is_none(), "a device lost before its window attached it is offered to no other job");
    drop(held);
}
