use crate::gpu::{DEFAULT_TOLERANCE, composite_tolerance};

fn adapter(backend: wgpu::Backend, vendor: u32, name: &str) -> wgpu::AdapterInfo {
    wgpu::AdapterInfo {
        name: name.into(),
        vendor,
        ..wgpu::AdapterInfo::new(wgpu::DeviceType::DiscreteGpu, backend)
    }
}

fn tolerance(backend: wgpu::Backend, vendor: u32, name: &str, draws: usize) -> u8 {
    composite_tolerance(&adapter(backend, vendor, name)).for_draws(draws)
}

#[test]
fn composite_tolerance_is_three_for_nvidia_dx12_and_two_on_other_measured_adapters() {
    for draws in [2, 8] {
        assert_eq!(tolerance(wgpu::Backend::Dx12, 0x10DE, "NVIDIA GeForce", draws), 3);
        assert_eq!(
            tolerance(wgpu::Backend::Vulkan, 0x10DE, "NVIDIA GeForce", draws),
            DEFAULT_TOLERANCE,
            "NVIDIA under Vulkan is not measured and stays at 2"
        );
        assert_eq!(tolerance(wgpu::Backend::Gl, 0x10DE, "NVIDIA GeForce", draws), DEFAULT_TOLERANCE);
        assert_eq!(tolerance(wgpu::Backend::Dx12, 0x1002, "AMD Radeon Graphics", draws), DEFAULT_TOLERANCE);
        assert_eq!(
            tolerance(wgpu::Backend::Dx12, 0x1414, "Microsoft Basic Render Driver", draws),
            DEFAULT_TOLERANCE
        );
        assert_eq!(tolerance(wgpu::Backend::Dx12, 0x8086, "Intel Iris Xe", draws), DEFAULT_TOLERANCE);
        assert_eq!(tolerance(wgpu::Backend::Metal, 0x106B, "Apple M4 Pro", draws), DEFAULT_TOLERANCE);
    }
}

#[test]
fn lavapipe_composite_tolerance_grows_one_per_draw() {
    let lavapipe = |draws| tolerance(wgpu::Backend::Vulkan, 0x10005, "llvmpipe (LLVM 20.1.2, 256 bits)", draws);
    assert_eq!(lavapipe(2), 3);
    assert_eq!(lavapipe(4), 5);
    assert_eq!(lavapipe(8), 9);
    assert_eq!(lavapipe(10_000), u8::MAX);
    assert_eq!(tolerance(wgpu::Backend::Gl, 0x10005, "llvmpipe", 4), DEFAULT_TOLERANCE, "only lavapipe's Vulkan is measured");
}

#[test]
fn try_new_returns_error_without_panicking_when_no_gpu() {
    match crate::gpu::GpuRenderer::try_new() {
        Ok(gpu) => assert!(!gpu.adapter_info().name.is_empty()),
        Err(err) => assert!(err.starts_with("no GPU adapter:"), "unexpected error: {err}"),
    }
}

#[test]
fn every_kind_layer_bounds_match_rune() {
    use rune::render::{Instance, Kind};
    let make = |kind_f: f32, p0: f32, p2: f32, uv: [f32; 4], clip: [f32; 4]| crate::Primitive {
        node: 0,
        source: String::new(),
        rect: [20.0, 30.0, 40.0, 50.0],
        radii: [0.0; 4],
        fill: [1.0; 4],
        border: [0.0; 4],
        params: [p0, kind_f, p2, 0.0],
        uv,
        clip,
        fade: [0.0; 4],
        fade_origin: None,
        turn: None,
        clip_radii: None,
    };
    let clips = [crate::NO_CLIP, [15.0, 22.0, 65.0, 75.0]];
    for raw in 0..Kind::COUNT as u8 {
        let kind = Kind::from_u8(raw).expect("dense Kind discriminants");
        if matches!(kind, Kind::Layer | Kind::LayerEnd) {
            continue;
        }
        for &clip in &clips {
            for &p2 in &[0.0f32, 4.5, 7.0, 12.0] {
                let p = make(kind.as_f32(), 0.0, p2, [0.0; 4], clip);
                let inst = Instance::from(&p);
                assert_eq!(
                    crate::layer::primitive_layer_bounds(&p),
                    inst.layer_bounds(),
                    "{kind:?} p2={p2} clip={clip:?}"
                );
            }
            if matches!(kind, Kind::Rect | Kind::Shadow) {
                let p = make(kind.as_f32(), 0.0, 10.0, [2.0, 4.0, -30.0, 40.0], clip);
                let inst = Instance::from(&p);
                assert_eq!(
                    crate::layer::primitive_layer_bounds(&p),
                    inst.layer_bounds(),
                    "banded {kind:?} clip={clip:?}"
                );
            }
            if kind == Kind::Glyph {
                let p = make(kind.as_f32(), 0.65, 0.0, [0.0; 4], clip);
                let inst = Instance::from(&p);
                let got = crate::layer::primitive_layer_bounds(&p);
                let want = inst.layer_bounds();
                for (a, b) in got.into_iter().zip(want) {
                    assert!((a - b).abs() < 1e-5, "rotated glyph clip={clip:?}: {got:?} vs {want:?}");
                }
            }
        }
    }
    // Unknown/out-of-range kinds match rune's None fallback (including banded uv not firing).
    for &bad in &[-1.0f32, 1.5, 14.0, 99.0] {
        for &clip in &clips {
            let p = make(bad, 0.0, 10.0, [2.0, 4.0, -30.0, 40.0], clip);
            let inst = Instance::from(&p);
            assert_eq!(
                crate::layer::primitive_layer_bounds(&p),
                inst.layer_bounds(),
                "unknown kind {bad} clip={clip:?}"
            );
        }
    }
}
