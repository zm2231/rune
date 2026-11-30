//! The devices an app's windows and overlays draw with, which a new surface can share instead of
//! making its own (`GpuPool`).
//!
//! The pool holds them weakly: a device goes when the last surface drawing with it lets go of
//! it, as a window that releases its GPU when closed does. While any surface still draws with a
//! device, the pool offers it, whichever surface made it and in whatever order they close.

use std::sync::{Arc, Weak};

use crate::render::Gpu;

/// The app's live devices, in the order they were made.
#[derive(Default)]
pub(crate) struct GpuPool {
    devices: Vec<Weak<Gpu>>,
}

impl GpuPool {
    /// The first device a window or overlay still draws with that isn't lost.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
    pub(crate) fn live(&self) -> Option<Arc<Gpu>> { self.find(|_| true) }

    /// The first live device that isn't lost for which `serves` holds.
    pub(crate) fn find(&self, mut serves: impl FnMut(&Arc<Gpu>) -> bool) -> Option<Arc<Gpu>> {
        self.devices.iter().filter_map(Weak::upgrade).find(|gpu| !gpu.is_lost() && serves(gpu))
    }

    /// Whether the pool offers `gpu`: it holds it and it isn't lost.
    #[cfg(any(test, not(any(target_os = "macos", target_arch = "wasm32"))))]
    pub(crate) fn holds(&self, gpu: &Arc<Gpu>) -> bool { self.find(|pooled| Arc::ptr_eq(pooled, gpu)).is_some() }

    /// A surface draws with `gpu`: later ones may share it.
    pub(crate) fn add(&mut self, gpu: &Arc<Gpu>) {
        self.prune();
        if !self.devices.iter().any(|d| std::ptr::eq(d.as_ptr(), Arc::as_ptr(gpu))) {
            self.devices.push(Arc::downgrade(gpu));
        }
    }

    /// `gpu` can't serve a new surface (it failed one, or was lost): it isn't offered again.
    pub(crate) fn forget(&mut self, gpu: &Gpu) {
        self.devices.retain(|d| !std::ptr::eq(d.as_ptr(), gpu));
        self.prune();
    }

    /// Lost devices aren't offered again.
    pub(crate) fn forget_lost(&mut self) { self.prune(); }

    fn prune(&mut self) {
        self.devices.retain(|d| d.upgrade().is_some_and(|gpu| !gpu.is_lost()));
    }
}
