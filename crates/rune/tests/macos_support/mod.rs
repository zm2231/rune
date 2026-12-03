#![allow(dead_code)]
#![allow(unsafe_code)]

pub mod child_exe;

use std::process::Command;
use std::time::Duration;
use objc2::{class, msg_send, rc::Retained, runtime::{AnyObject, Bool}};
use objc2_foundation::{NSArray, NSPoint, NSString};
use rune::AppHandle;

pub const CUA_DRIVER: &str = "/Applications/CuaDriver.app/Contents/MacOS/cua-driver";

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWarpMouseCursorPosition(point: NSPoint) -> i32;
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CGEventGetLocation(event: *mut std::ffi::c_void) -> NSPoint;
    fn CGEventCreateMouseEvent(
        source: *const std::ffi::c_void,
        kind: u32,
        at: NSPoint,
        button: u32,
    ) -> *mut std::ffi::c_void;
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
    fn CGPreflightPostEventAccess() -> bool;
    fn CFRelease(object: *mut std::ffi::c_void);
}

pub fn on_main<S: 'static, T: Send + 'static>(handle: &AppHandle<S>, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    handle.update(move |_, _| {
        tx.send(f()).ok();
    });
    rx.recv_timeout(Duration::from_secs(10)).expect("event thread stalled")
}

pub fn wait(what: &str, f: impl Fn() -> bool) {
    let start = rune::time::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// For a helper app a test starts through [`child_exe::ChildExe`]: ends this process once the
/// test that started it is gone, however the test ended, including before this runs.
pub fn exit_with_parent() {
    let parent: u32 = rune::env::var(child_exe::PARENT)
        .and_then(|pid| pid.parse().ok())
        .expect("a helper started through ChildExe::command");
    std::thread::spawn(move || {
        if let Err(error) = wait_for_exit(parent) {
            eprintln!("helper: can't watch the test that started it: {error}");
            std::process::exit(1)
        }
        std::process::exit(0)
    });
}

fn wait_for_exit(parent: u32) -> std::io::Result<()> {
    // SAFETY: `kqueue` takes no arguments; `kevent` gets a zeroed, filled-in change for the queue
    // it returned and a single-entry output buffer, both live for each call.
    unsafe {
        let queue = libc::kqueue();
        if queue < 0 { return Err(std::io::Error::last_os_error()) }
        let mut watch: libc::kevent = std::mem::zeroed();
        watch.ident = parent as libc::uintptr_t;
        watch.filter = libc::EVFILT_PROC;
        watch.flags = libc::EV_ADD | libc::EV_ONESHOT;
        watch.fflags = libc::NOTE_EXIT;
        if libc::kevent(queue, &watch, 1, std::ptr::null_mut(), 0, std::ptr::null()) < 0 {
            let error = std::io::Error::last_os_error();
            libc::close(queue);
            return if error.raw_os_error() == Some(libc::ESRCH) { Ok(()) } else { Err(error) };
        }
        let mut event: libc::kevent = std::mem::zeroed();
        while std::os::unix::process::parent_id() == parent
            && libc::kevent(queue, std::ptr::null(), 0, &mut event, 1, std::ptr::null()) < 0
        {
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted {
                libc::close(queue);
                return Err(error);
            }
        }
        libc::close(queue);
        Ok(())
    }
}

pub fn warp((x, y): (f64, f64)) {
    // SAFETY: `CGWarpMouseCursorPosition` takes a plain `NSPoint` by value.
    unsafe {
        CGWarpMouseCursorPosition(NSPoint::new(x, y));
    }
}

pub fn can_post_events() -> bool {
    // SAFETY: `CGPreflightPostEventAccess` takes no arguments and has no preconditions.
    unsafe { CGPreflightPostEventAccess() }
}

/// AppKit tracks a running session from the window server, which never saw the posted press; a
/// real left-button release where the pointer is ends it.
pub fn release_real_button() {
    // SAFETY: creates temporary CoreGraphics events with null source, reads/posts them, and releases each once.
    unsafe {
        let here = CGEventCreate(std::ptr::null());
        let at = CGEventGetLocation(here);
        CFRelease(here);
        let up = CGEventCreateMouseEvent(std::ptr::null(), 2, at, 0);
        CGEventPost(0, up);
        CFRelease(up);
    }
}

/// The drag pasteboard's first item: its file URL, and the path list Finder also reads.
pub fn drag_pasteboard() -> (Option<String>, Option<String>) {
    // SAFETY: invoked on the AppKit main thread (`on_main`); reads standard drag pasteboard types.
    unsafe {
        let name = NSString::from_str("Apple CFPasteboard drag");
        let board: *mut AnyObject = msg_send![class!(NSPasteboard), pasteboardWithName: &*name];
        let url: Option<Retained<NSString>> = msg_send![board, stringForType: &*NSString::from_str("public.file-url")];
        let names: Option<Retained<NSArray<NSString>>> =
            msg_send![board, propertyListForType: &*NSString::from_str("NSFilenamesPboardType")];
        (url.map(|u| u.to_string()), names.and_then(|n| n.iter().next().map(|s| s.to_string())))
    }
}

pub fn app_active() -> bool {
    // SAFETY: invoked on the AppKit main thread (`on_main`); queries `NSApplication.isActive`.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let active: Bool = msg_send![app, isActive];
        active.as_bool()
    }
}

pub fn frontmost_pid() -> i32 {
    // SAFETY: invoked on the AppKit main thread (`on_main`); `app` is checked non-null before querying `processIdentifier`.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: *mut AnyObject = msg_send![workspace, frontmostApplication];
        if app.is_null() {
            return 0;
        }
        msg_send![app, processIdentifier]
    }
}

/// Hands the focus to the helper. macOS only lets the active app pass activation on, so when
/// nobody yields this falls back to CuaDriver's `bring_to_front`.
pub fn activate_helper(handle: &AppHandle<()>, pid: i32) {
    wait("the helper to launch", || {
        on_main(handle, move || {
            // SAFETY: invoked on the AppKit main thread (`on_main`); `app` is checked non-null before querying `isFinishedLaunching`.
            unsafe {
                let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
                !app.is_null() && {
                    let done: Bool = msg_send![app, isFinishedLaunching];
                    done.as_bool()
                }
            }
        })
    });
    on_main(handle, move || {
        // SAFETY: invoked on the AppKit main thread (`on_main`); ObjC safely ignores messaging nil if the helper already exited.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
            // NSApplicationActivateIgnoringOtherApps
            let _: Bool = msg_send![app, activateWithOptions: 1usize << 1];
        }
    });
    let helper_front = || on_main(handle, move || frontmost_pid() == pid);
    let start = rune::time::now();
    while !helper_front() && start.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !helper_front() {
        let status = Command::new(CUA_DRIVER)
            .arg("bring_to_front")
            .arg(format!(r#"{{"pid":{pid}}}"#))
            .stdout(std::process::Stdio::null())
            .status();
        assert!(status.is_ok_and(|s| s.success()), "couldn't hand the focus to the helper (needs {CUA_DRIVER})");
    }
    wait("the helper to be frontmost", helper_front);
}
