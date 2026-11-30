pub(crate) mod accent;
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
pub(crate) mod activation;
pub(crate) mod app_icon;
#[cfg(target_os = "linux")]
pub(crate) mod cpu_frames;
pub(crate) mod desktop_settings;
#[cfg(target_os = "macos")]
pub(crate) mod display_link;
#[cfg(any(all(test, not(any(target_arch = "wasm32", target_os = "ios"))), target_os = "macos"))]
pub(crate) mod display_link_machine;
#[cfg(target_vendor = "apple")]
pub mod embed;
#[cfg(any(all(test, not(target_arch = "wasm32")), target_vendor = "apple"))]
pub(crate) mod embed_frame;
#[cfg(any(test, all(target_arch = "wasm32", feature = "webgl")))]
pub(crate) mod gl_links;
pub(crate) mod ime;
#[cfg(any(test, target_os = "ios"))]
pub mod ios;
pub(crate) mod languages;
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
pub(crate) mod layer_shell;
#[cfg(any(all(test, not(any(target_arch = "wasm32", target_os = "ios"))), all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub(crate) mod layer_shell_machine;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_vendor = "apple")]
pub(crate) mod objc_class;
#[cfg(target_vendor = "apple")]
pub(crate) use rune_core::main_queue;
#[cfg(any(test, target_vendor = "apple"))]
pub(crate) mod objc_boundary;
#[cfg(any(test, all(target_os = "linux", feature = "dbus")))]
pub(crate) mod portal;
#[cfg(any(test, all(target_os = "linux", feature = "dbus")))]
pub(crate) mod portal_appearance;
pub(crate) mod preferences;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod ready_signal;
pub(crate) mod reopen;
pub(crate) mod scroll_bars;
#[cfg(any(target_os = "windows", target_vendor = "apple"))]
pub(crate) mod thread_priority;
#[cfg(any(all(test, not(any(target_arch = "wasm32", target_os = "ios"))), all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub(crate) mod wayland;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(any(target_arch = "wasm32", all(test, not(target_os = "ios"))))]
pub(crate) mod web_math;
#[cfg(target_os = "windows")]
pub(crate) mod win32;
#[cfg(all(test, not(target_os = "windows")))]
#[path = "platform/win32/backdrop.rs"]
pub(crate) mod win32_backdrop;
#[cfg(all(test, not(target_os = "windows")))]
#[path = "platform/win32/layered.rs"]
pub(crate) mod win32_layered;
#[cfg(any(test, all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub(crate) mod x11;
