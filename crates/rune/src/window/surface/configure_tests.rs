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

#[test]
fn a_raced_configure_is_made_again_and_says_so_with_its_window() {
    let mut outcomes = [true, true, false].into_iter();
    let mut made = 0;
    let mut lines = Vec::new();
    let raced = again_while_raced(Some(0x5030a), || { made += 1; outcomes.next().unwrap() }, |&raced| raced, |line| lines.push(line.to_owned()));
    assert!(!raced);
    assert_eq!(made, 3);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|line| line.contains("0x5030a")));
    assert!(lines[0].contains(&format!("attempt 2 of {RACED_TRIES}")) && lines[1].contains(&format!("attempt 3 of {RACED_TRIES}")));
}

#[test]
fn a_configure_that_keeps_racing_stops_after_its_tries() {
    let mut made = 0;
    let mut lines = 0;
    assert!(again_while_raced(None, || { made += 1; true }, |&raced| raced, |_| lines += 1));
    assert_eq!(made, RACED_TRIES);
    assert_eq!(lines, RACED_TRIES - 1);
}

#[test]
fn a_configure_that_did_not_race_is_made_once_and_logs_nothing() {
    let mut made = 0;
    let mut lines = 0;
    again_while_raced(Some(1), || { made += 1; false }, |&raced| raced, |_| lines += 1);
    assert_eq!((made, lines), (1, 0));
}
