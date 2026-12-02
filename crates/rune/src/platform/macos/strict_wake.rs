#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock, PoisonError};
use crate::time::Instant;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopWakeUp(run_loop: *mut c_void);
}

unsafe extern "C" {
    static _dispatch_source_type_timer: u8;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    fn dispatch_source_create(kind: *const u8, handle: usize, mask: usize, queue: *mut c_void) -> *mut c_void;
    fn dispatch_set_context(object: *mut c_void, context: *mut c_void);
    fn dispatch_source_set_event_handler_f(source: *mut c_void, handler: extern "C" fn(*mut c_void));
    fn dispatch_source_set_timer(source: *mut c_void, start: u64, interval: u64, leeway: u64);
    fn dispatch_resume(object: *mut c_void);
    fn dispatch_time(when: u64, delta: i64) -> u64;
}

const DISPATCH_TIMER_STRICT: usize = 0x1;
const QOS_CLASS_USER_INTERACTIVE: isize = 0x21;
const DISPATCH_TIME_NOW: u64 = 0;
const DISPATCH_TIME_FOREVER: u64 = u64::MAX;

struct Timer {
    source: usize,
    due: Mutex<Option<Instant>>,
}

static TIMER: OnceLock<&'static Timer> = OnceLock::new();

impl Timer {
    fn shared() -> &'static Timer {
        TIMER.get_or_init(|| {
            // SAFETY: the timer source type is libdispatch's static, a global queue lives for the
            // process, and a timer source takes no handle and the strict flag as its mask.
            let source = unsafe {
                dispatch_source_create(&raw const _dispatch_source_type_timer, 0, DISPATCH_TIMER_STRICT,
                    dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE, 0))
            };
            assert!(!source.is_null(), "a strict dispatch timer");
            let timer: &'static Timer = Box::leak(Box::new(Timer { source: source as usize, due: Mutex::new(None) }));
            // SAFETY: `timer` is leaked, so it outlives the source, which can't fire before it is
            // resumed here with its context and handler set.
            unsafe {
                dispatch_set_context(source, std::ptr::from_ref(timer).cast_mut().cast());
                dispatch_source_set_event_handler_f(source, fire);
                dispatch_source_set_timer(source, DISPATCH_TIME_FOREVER, DISPATCH_TIME_FOREVER, 0);
                dispatch_resume(source);
            }
            timer
        })
    }

    fn set(&self, at: Option<Instant>, now: Instant) {
        let start = at.map_or(DISPATCH_TIME_FOREVER, |at| {
            let delta = i64::try_from(at.saturating_duration_since(now).as_nanos()).unwrap_or(i64::MAX);
            // SAFETY: dispatch_time only reads the clock.
            unsafe { dispatch_time(DISPATCH_TIME_NOW, delta) }
        });
        // SAFETY: the source is a live timer source for the process.
        unsafe { dispatch_source_set_timer(self.source as *mut c_void, start, DISPATCH_TIME_FOREVER, 0) }
    }
}

extern "C" fn fire(context: *mut c_void) {
    // SAFETY: the context is the leaked `Timer` set before the source was resumed.
    let timer = unsafe { &*context.cast::<Timer>() };
    let due = timer.due.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = *due else { return };
    let now = crate::time::now();
    if now < at {
        timer.set(Some(at), now);
        return;
    }
    // SAFETY: the main run loop is valid for the process, and waking it is thread-safe.
    unsafe { CFRunLoopWakeUp(CFRunLoopGetMain()) }
}

pub(crate) fn arm(at: Option<Instant>) {
    let timer = match (at, TIMER.get()) {
        (None, None) => return,
        (_, Some(timer)) => *timer,
        (Some(_), None) => Timer::shared(),
    };
    let mut due = timer.due.lock().unwrap_or_else(PoisonError::into_inner);
    if *due == at { return; }
    *due = at;
    timer.set(at, crate::time::now());
}
