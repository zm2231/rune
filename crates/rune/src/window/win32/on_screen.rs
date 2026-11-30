//! Windows: the swap chain's count of presents, as the cloak's log names them.

#![allow(unsafe_code)]

/// The swap chain's count for the present it took last. None when the surface has no DX12 swap
/// chain or doesn't count.
pub(in crate::window) fn last_present(surface: &wgpu::Surface) -> Option<u32> {
    // SAFETY: reads the live swap chain's count; no handle outlives the call.
    unsafe {
        let swap_chain = surface.as_hal::<wgpu::hal::api::Dx12>()?.swap_chain()?;
        swap_chain.GetLastPresentCount().ok()
    }
}
