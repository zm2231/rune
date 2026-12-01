use super::submit_raced;
use wgpu::wgc::{error::ContextError, present::ConfigureSurfaceError};

fn refused(error: ConfigureSurfaceError) -> wgpu::Error {
    let source = Box::new(ContextError { fn_ident: "Surface::configure", source: Box::new(error), label: String::new() });
    wgpu::Error::Validation { source, description: String::new() }
}

#[test]
fn a_submission_inside_the_wait_is_tried_again() {
    assert!(submit_raced(&refused(ConfigureSurfaceError::GpuWaitTimeout)));
}

#[test]
fn a_surface_refusal_is_not_tried_again() {
    assert!(!submit_raced(&refused(ConfigureSurfaceError::PreviousOutputExists)));
    assert!(!submit_raced(&wgpu::Error::OutOfMemory { source: Box::new(ConfigureSurfaceError::GpuWaitTimeout) }));
}
