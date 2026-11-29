//! Windows: whether a present has reached the screen, from its swap chain's frame statistics.
//! A present that finished on the GPU, or whose swap chain has room again, may still not be
//! composed: a window uncloaked then shows DWM's white until a frame of it is.

#![allow(unsafe_code)]

use windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS;

/// The swap chain's count for the present it took last, which the statistics name once that
/// present is on screen. None when the surface has no DX12 swap chain or doesn't count.
pub(in crate::window) fn last_present(surface: &wgpu::Surface) -> Option<u32> {
    // SAFETY: reads the live swap chain's count; no handle outlives the call.
    unsafe {
        let swap_chain = surface.as_hal::<wgpu::hal::api::Dx12>()?.swap_chain()?;
        swap_chain.GetLastPresentCount().ok()
    }
}

/// Whether the compositor has shown `present` (a `last_present` count) or a later present.
/// False while the statistics aren't available yet (a swap chain DWM hasn't composed reports
/// them disjoint).
pub(in crate::window) fn shown(surface: &wgpu::Surface, present: u32) -> bool {
    // SAFETY: fills one DXGI_FRAME_STATISTICS from the live swap chain; no handle outlives the call.
    unsafe {
        let Some(swap_chain) = surface.as_hal::<wgpu::hal::api::Dx12>().and_then(|h| h.swap_chain()) else { return false };
        let mut stats = DXGI_FRAME_STATISTICS::default();
        swap_chain.GetFrameStatistics(&mut stats).is_ok() && stats.PresentCount.wrapping_sub(present) as i32 >= 0
    }
}
