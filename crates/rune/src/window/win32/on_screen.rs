//! Windows: whether a present has reached the screen, from its swap chain's frame statistics.
//! A present that finished on the GPU, or whose swap chain has room again, may still not be
//! composed: a window uncloaked then shows DWM's white until a frame of it is.

#![allow(unsafe_code)]

use windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS;

use crate::platform::win32::Statistics;

/// The swap chain's count for the present it took last, which the statistics name once that
/// present is on screen. None when the surface has no DX12 swap chain or doesn't count.
pub(in crate::window) fn last_present(surface: &wgpu::Surface) -> Option<u32> {
    // SAFETY: reads the live swap chain's count; no handle outlives the call.
    unsafe {
        let swap_chain = surface.as_hal::<wgpu::hal::api::Dx12>()?.swap_chain()?;
        swap_chain.GetLastPresentCount().ok()
    }
}

/// The swap chain's frame statistics, or the HRESULT that refused them (a swap chain DWM hasn't
/// composed reports them disjoint; zero when the surface has no DX12 swap chain).
pub(in crate::window) fn statistics(surface: &wgpu::Surface) -> Result<Statistics, i32> {
    // SAFETY: fills one DXGI_FRAME_STATISTICS from the live swap chain; no handle outlives the call.
    unsafe {
        let Some(swap_chain) = surface.as_hal::<wgpu::hal::api::Dx12>().and_then(|h| h.swap_chain()) else { return Err(0) };
        let mut stats = DXGI_FRAME_STATISTICS::default();
        swap_chain.GetFrameStatistics(&mut stats).map_err(|e| e.code().0)?;
        Ok(Statistics { present_count: stats.PresentCount, present_refresh: stats.PresentRefreshCount, sync_refresh: stats.SyncRefreshCount })
    }
}
