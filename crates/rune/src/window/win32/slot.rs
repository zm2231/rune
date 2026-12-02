//! Windows: when a window's or an overlay's swap chain can take its next frame. It holds at most
//! one frame the compositor hasn't shown (`FRAME_LATENCY`), and its waitable object is signalled
//! when it can take another. wgpu doesn't wait on it
//! (`Dx12UseFrameLatencyWaitableObject::DontWait`): a frame that blocked in `acquire` would be
//! built from the input that came before the wait, and the input that came during it would wait a
//! frame more. Instead a surface that wants a frame while the swap chain is full asks a
//! thread-pool wait to wake the loop when it isn't; the loop then handles every input that came
//! meanwhile, and the frame is built from all of it. Nothing waits, and no thread runs, while the
//! surface draws nothing.

#![allow(unsafe_code)]

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, RegisterWaitForSingleObject, UnregisterWaitEx, WT_EXECUTEINWAITTHREAD, WT_EXECUTEONLYONCE, WaitForSingleObject,
};

/// How long a registered wait waits before it comes back without the signal: a swap chain that
/// was made again or lost never signals the object the wait holds (`Room::came_back`).
const GIVE_UP_MS: u32 = 100;

pub(crate) use crate::window::room::{Back, Take};
use crate::window::room::{Room, Waitable, Waited};

/// One surface's swap chain, as the next frame sees it: an app window's or an overlay's
/// (`window::room`).
pub(crate) type Slot = Room<Wait>;

impl Room<Wait> {
    /// Takes room on `surface`'s swap chain, polling or waiting on its DX12 waitable object;
    /// `wake` asks the loop for the frame from the thread-pool thread; `device` is the one the
    /// surface's frames are drawn on.
    pub(crate) fn take_surface(&mut self, surface: &wgpu::Surface, device: Option<&wgpu::Device>, wake: impl Fn() + Send + 'static) -> Take {
        self.take_object(waitable(surface), device, wake)
    }

    /// `take_surface` on the swap chain's object, `waitable`.
    pub(crate) fn take_object(&mut self, waitable: Option<HANDLE>, device: Option<&wgpu::Device>, wake: impl Fn() + Send + 'static) -> Take {
        let object = waitable.map(|handle| Object { handle, wake: Cell::new(Some(Box::new(wake))) });
        self.take(object.as_ref(), || poll(device))
    }

    /// Whether the compositor has taken the frame `surface` owes, without waiting.
    pub(crate) fn poll_surface(&mut self, surface: &wgpu::Surface, device: Option<&wgpu::Device>) -> bool {
        let object = waitable(surface).map(|handle| Object { handle, wake: Cell::new(None) });
        self.poll_taken(object.as_ref(), || poll(device))
    }

    pub(crate) fn resize_surface(&mut self, queue: &wgpu::Queue, device: &wgpu::Device, now: crate::time::Instant) -> bool {
        let idle = !matches!(rune_gpu::health::poll(device, wgpu::PollType::Poll), Ok(wgpu::PollStatus::Poll));
        match self.resize(now, idle) {
            crate::window::room::Resize::Now => true,
            crate::window::room::Resize::Waits => false,
            crate::window::room::Resize::Marks(queued) => {
                queue.on_submitted_work_done(move || queued.finish());
                false
            }
        }
    }

    /// A frame was presented on `queue`'s device: the GPU says when it finished it.
    pub(crate) fn presented_on(&mut self, queue: &wgpu::Queue) {
        let drawn = self.presented();
        queue.on_submitted_work_done(move || drawn.finish());
    }
}

/// Drives `device`'s callbacks, as `Drawn`'s, without waiting.
pub(crate) fn poll(device: Option<&wgpu::Device>) {
    if let Some(device) = device { rune_gpu::health::poll(device, wgpu::PollType::Poll).ok(); }
}

fn waitable(surface: &wgpu::Surface) -> Option<HANDLE> {
    // SAFETY: the object is the live swap chain's; a wait waits on its own duplicated copy.
    unsafe { surface.as_hal::<wgpu::hal::api::Dx12>().and_then(|h| h.waitable_handle()).map(|h| h.0) }
}

/// The swap chain's object as `Room` asks it, with the loop's wake for a wait.
struct Object {
    handle: HANDLE,
    wake: Cell<Option<Box<dyn Fn() + Send>>>,
}

impl Waitable for Object {
    type Wait = Wait;

    fn poll(&self) -> bool {
        // SAFETY: the swap chain's live object; a zero timeout only polls it, taking its count
        // when it is signalled.
        unsafe { WaitForSingleObject(self.handle, 0) == WAIT_OBJECT_0 }
    }

    fn wait(&self) -> Option<Wait> { Wait::register(self.handle, self.wake.take()?) }
}

/// A one-shot thread-pool wait on a copy of the swap chain's object, so wgpu closing its handle
/// (a reconfigure makes a new one) never leaves the wait on a closed handle.
pub(crate) struct Wait {
    wait: HANDLE,
    object: HANDLE,
    context: *mut Context,
}

/// What the wait's callback reaches: the loop's wake, and whether it gave up.
struct Context {
    wake: Box<dyn Fn() + Send>,
    timed_out: AtomicBool,
}

impl Waited for Wait {
    fn timed_out(&self) -> bool {
        // SAFETY: `context` lives until `drop`.
        unsafe { (*self.context).timed_out.load(Ordering::Acquire) }
    }
}

impl Wait {
    fn register(object: HANDLE, wake: Box<dyn Fn() + Send>) -> Option<Wait> {
        let mut copy: HANDLE = std::ptr::null_mut();
        // SAFETY: duplicates a live handle of this process into this process.
        let ok = unsafe { DuplicateHandle(GetCurrentProcess(), object, GetCurrentProcess(), &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) };
        if ok == 0 { return None; }
        let context = Box::into_raw(Box::new(Context { wake, timed_out: AtomicBool::new(false) }));
        let mut wait: HANDLE = std::ptr::null_mut();
        // SAFETY: `context` lives until `drop` has unregistered the wait and its callback is done;
        // the callback only reads it.
        let ok = unsafe { RegisterWaitForSingleObject(&mut wait, copy, Some(came), context.cast(), GIVE_UP_MS, WT_EXECUTEONLYONCE | WT_EXECUTEINWAITTHREAD) };
        if ok == 0 {
            // SAFETY: both are ours and unused.
            unsafe { drop(Box::from_raw(context)); CloseHandle(copy); }
            return None;
        }
        Some(Wait { wait, object: copy, context })
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        // SAFETY: waits for a running callback to finish, so `wake` is no longer in use.
        unsafe {
            UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE);
            drop(Box::from_raw(self.context));
            CloseHandle(self.object);
        }
    }
}

unsafe extern "system" fn came(context: *mut c_void, timed_out: bool) {
    // SAFETY: the `Box` `register` made, alive until the wait is unregistered.
    let context = unsafe { &*(context as *const Context) };
    context.timed_out.store(timed_out, Ordering::Release);
    (context.wake)();
}

#[cfg(test)]
#[path = "slot_tests.rs"]
mod tests;
