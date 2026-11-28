#![allow(unsafe_code)]

#[derive(Clone, Copy)]
pub(crate) struct Priority {
    #[cfg(target_os = "windows")]
    level: i32,
    #[cfg(target_vendor = "apple")]
    class: libc::qos_class_t,
}

pub(crate) fn current() -> Priority {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: this thread's pseudo-handle.
        let level = unsafe { windows_sys::Win32::System::Threading::GetThreadPriority(windows_sys::Win32::System::Threading::GetCurrentThread()) };
        Priority { level }
    }
    #[cfg(target_vendor = "apple")]
    {
        let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
        let mut relative = 0;
        // SAFETY: this thread's handle, and out-pointers to a `qos_class_t` and an `int`, which
        // the call fills with one of the classes the type names.
        unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut relative) };
        Priority { class }
    }
    #[cfg(not(any(target_os = "windows", target_vendor = "apple")))]
    Priority {}
}

pub(crate) fn adopt(priority: Priority) {
    #[cfg(target_os = "windows")]
    // SAFETY: this thread's pseudo-handle; a priority another thread of this process has.
    unsafe { windows_sys::Win32::System::Threading::SetThreadPriority(windows_sys::Win32::System::Threading::GetCurrentThread(), priority.level) };
    #[cfg(target_vendor = "apple")]
    if !matches!(priority.class, libc::qos_class_t::QOS_CLASS_UNSPECIFIED) {
        // SAFETY: sets the calling thread's own class, one another thread of this process has.
        unsafe { libc::pthread_set_qos_class_self_np(priority.class, 0) };
    }
    #[cfg(not(any(target_os = "windows", target_vendor = "apple")))]
    let _ = priority;
}
