//! Pure state machines for a window's lifetime, sight, reveal, minimize, rest, first frame, wake
//! work and frame geometry.

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) mod first_frame;
pub(crate) mod frame;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod heap_trim;
#[cfg(any(not(any(target_arch = "wasm32", target_os = "ios")), feature = "tooling", debug_assertions))]
pub(in crate::window) mod life;
pub(in crate::window) mod minimize;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) mod reopen;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod rest;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) mod retire;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) mod reveal;
#[cfg(any(not(any(target_arch = "wasm32", target_os = "ios")), feature = "tooling", debug_assertions))]
pub(in crate::window) mod sight;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) mod wake;

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) use first_frame::{FinishedFlag, FirstFrame};
#[cfg(any(not(any(target_arch = "wasm32", target_os = "ios")), feature = "tooling", debug_assertions))]
pub(crate) use life::Life;
pub(crate) use minimize::{Minimize, MinimizeEvent};
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) use reopen::{LiveWindowState, ReopenState, apply_create_plan};
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) use rest::{Rest, RestEffect, RestEvent};
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) use retire::Retire;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) use reveal::{Found, Reveal, RevealEffect};
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) use sight::Cover;
#[cfg(any(feature = "tooling", debug_assertions))]
pub(crate) use sight::Sight;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(in crate::window) use wake::{WakeFacts, WakeWork};

#[cfg(test)]
#[path = "state/covered_tests.rs"]
mod covered_tests;
#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "ios"))))]
#[path = "state/heap_trim_tests.rs"]
mod heap_trim_tests;
#[cfg(test)]
#[path = "state/wake_tests.rs"]
mod wake_tests;
