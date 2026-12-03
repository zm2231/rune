#[cfg(target_os = "windows")]
pub(crate) mod drill;
pub(crate) mod events;
pub(super) mod loss;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) mod pool;

#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "ios"))))]
mod pool_tests;
