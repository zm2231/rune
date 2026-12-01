use super::*;
#[cfg(not(target_arch = "wasm32"))]
use wgpu::wgc::{error::ContextError, present::ConfigureSurfaceError};

#[test]
fn configured_key_and_generation_tolerate_poisoned_mutex() {
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = CONFIGURED.lock().unwrap();
        panic!("poison configured");
    })).is_err());
    assert!(CONFIGURED.is_poisoned());
    let key = 0x5EED_CAFE_usize;
    let g = configured_key(key);
    assert_eq!(generation_for_key(key), g);
    CONFIGURED.clear_poison();
}

#[cfg(not(target_arch = "wasm32"))]
fn refused(error: ConfigureSurfaceError) -> wgpu::Error {
    let source = Box::new(ContextError { fn_ident: "Surface::configure", source: Box::new(error), label: String::new() });
    wgpu::Error::Validation { source, description: String::new() }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_submission_inside_the_wait_is_tried_again() {
    assert!(submit_raced(&refused(ConfigureSurfaceError::GpuWaitTimeout)));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_surface_refusal_is_not_tried_again() {
    assert!(!submit_raced(&refused(ConfigureSurfaceError::PreviousOutputExists)));
    assert!(!submit_raced(&wgpu::Error::OutOfMemory { source: Box::new(ConfigureSurfaceError::GpuWaitTimeout) }));
}
