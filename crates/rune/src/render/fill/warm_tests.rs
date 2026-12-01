use super::*;

#[test]
fn warming_the_fill_draws_without_a_gpu_error() {
    let Some(gpu) = Gpu::test_headless() else { return };
    assert_eq!(Renderer::warm_fill_on(&gpu.adapter, OFFSCREEN_FORMAT), Ok(()));
}

#[test]
fn a_hardware_or_classic_present_leaves_the_warm_up_to_a_later_software_one() {
    let started = AtomicBool::new(false);
    assert!(!claims(&started, false, true));
    assert!(!claims(&started, true, false));
    assert!(claims(&started, true, true));
    assert!(!claims(&started, true, true));
}
