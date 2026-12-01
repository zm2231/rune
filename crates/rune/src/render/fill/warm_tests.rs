use super::*;

#[test]
fn warming_the_fill_draws_without_a_gpu_error() {
    let Some(gpu) = Gpu::test_headless() else { return };
    assert_eq!(Renderer::warm_fill_on(&gpu.adapter, OFFSCREEN_FORMAT), Ok(()));
}
