//! The devices an app's windows and overlays draw with, which a new surface can share instead of
//! making its own (`GpuPool`), and the device a window's hand-over job is making, which a job
//! started meanwhile can wait for (`Coming`).
//!
//! The pool holds them weakly: a device goes when the last surface drawing with it lets go of
//! it, as a window that releases its GPU when closed does. While any surface still draws with a
//! device, the pool offers it, whichever surface made it and in whatever order they close.

use std::sync::{Arc, Weak};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::sync::{Condvar, Mutex};

use crate::render::Gpu;

/// The app's live devices, in the order they were made.
#[derive(Default)]
pub(crate) struct GpuPool {
    devices: Vec<Weak<Gpu>>,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    coming: Weak<Coming>,
}

impl GpuPool {
    /// The first device a window or overlay still draws with that isn't lost.
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn live(&self) -> Option<Arc<Gpu>> { self.find(|_| true) }

    /// The first live device that isn't lost for which `serves` holds.
    pub(crate) fn find(&self, mut serves: impl FnMut(&Arc<Gpu>) -> bool) -> Option<Arc<Gpu>> {
        self.devices.iter().filter_map(Weak::upgrade).find(|gpu| !gpu.is_lost() && serves(gpu))
    }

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

    /// The device a hand-over job is making now, if one is.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn coming(&self) -> Option<Arc<Coming>> {
        self.coming.upgrade().filter(|coming| match &*coming.state.lock().unwrap_or_else(|e| e.into_inner()) {
            Settled::Making => true,
            Settled::Made(gpu) => !gpu.is_lost(),
            Settled::None => false,
        })
    }

    /// A hand-over job starts making a device: jobs started before it settles may wait for it.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn making(&mut self) -> Making {
        let coming = Arc::new(Coming::default());
        self.coming = Arc::downgrade(&coming);
        Making(coming)
    }

    fn prune(&mut self) {
        self.devices.retain(|d| d.upgrade().is_some_and(|gpu| !gpu.is_lost()));
    }
}

/// A device a hand-over job is making, settled once (`Settled`).
#[cfg(any(target_os = "windows", target_os = "linux"))]
#[derive(Default)]
pub(crate) struct Coming {
    state: Mutex<Settled>,
    changed: Condvar,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[derive(Default)]
enum Settled {
    /// The job is still making it.
    #[default]
    Making,
    /// The job made it and a surface on it.
    Made(Arc<Gpu>),
    /// The job made none: it failed, or deferred a software one.
    None,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
impl Coming {
    /// Waits until the job settles: its device, or none.
    #[cfg(target_os = "windows")]
    pub(crate) fn wait(&self) -> Option<Arc<Gpu>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match &*state {
                Settled::Making => state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner()),
                Settled::Made(gpu) => return Some(gpu.clone()),
                Settled::None => return None,
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn wait_unless(&self, stopped: &dyn Fn() -> bool) -> Option<Arc<Gpu>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match &*state {
                Settled::Making if stopped() => return None,
                Settled::Making => state = self.changed.wait_timeout(state, std::time::Duration::from_millis(50)).unwrap_or_else(|e| e.into_inner()).0,
                Settled::Made(gpu) => return Some(gpu.clone()),
                Settled::None => return None,
            }
        }
    }

    fn settle(&self, settled: Settled) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*state, Settled::Making) {
            *state = settled;
            self.changed.notify_all();
        }
    }
}

/// The making job's side of a `Coming`: it settles with the device (`made`), or without one when
/// dropped unsettled, so no job waits on a job that ended.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) struct Making(Arc<Coming>);

#[cfg(any(target_os = "windows", target_os = "linux"))]
impl Making {
    pub(crate) fn made(&self, gpu: &Arc<Gpu>) { self.0.settle(Settled::Made(gpu.clone())); }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn coming(&self) -> Arc<Coming> { self.0.clone() }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
impl Drop for Making {
    fn drop(&mut self) { self.0.settle(Settled::None); }
}
