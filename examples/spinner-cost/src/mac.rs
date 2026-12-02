#![allow(unsafe_code)]

use std::cell::Cell;
use std::ffi::c_void;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{Encode, Encoding, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use rune::raw_window_handle::RawWindowHandle;
use rune::time::Instant;
use rune::{SurfaceCounts, WindowHandle};

use crate::{Args, Kind, LEAD, PAD, ROW_H};

pub struct Probe {
    args: Args,
    main_thread: libc::mach_port_t,
    started: Cell<bool>,
}

impl Probe {
    pub fn start(args: Args) -> Probe {
        // SAFETY: names the calling (main) thread's own Mach port.
        let main_thread = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        Probe { args, main_thread, started: Cell::new(false) }
    }

    pub fn ready(&self, window: &WindowHandle) {
        if self.started.replace(true) {
            return;
        }
        if self.args.kind == Kind::Layer {
            add_layers(window, self.args);
        }
        let (args, main_thread, window) = (self.args, self.main_thread, window.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(args.warmup));
            let start = Snap::take(main_thread, &window);
            eprintln!("spinner-cost: measuring");
            std::thread::sleep(Duration::from_secs_f64(args.seconds));
            let end = Snap::take(main_thread, &window);
            println!("spinner-cost {}", report(args, &start, &end));
            std::process::exit(0);
        });
    }
}

struct Snap {
    at: Instant,
    task_ns: f64,
    main_ns: f64,
    idle_wakeups: u64,
    interrupt_wakeups: u64,
    billed_energy_nj: u64,
    instructions: u64,
    cycles: u64,
    counts: SurfaceCounts,
}

impl Snap {
    fn take(main_thread: libc::mach_port_t, window: &WindowHandle) -> Snap {
        let usage = rusage();
        let tick = timebase();
        Snap {
            at: rune::time::now(),
            task_ns: (usage.ri_user_time + usage.ri_system_time) as f64 * tick,
            main_ns: thread_ns(main_thread),
            idle_wakeups: usage.ri_pkg_idle_wkups,
            interrupt_wakeups: usage.ri_interrupt_wkups,
            billed_energy_nj: usage.ri_billed_energy,
            instructions: usage.ri_instructions,
            cycles: usage.ri_cycles,
            counts: window.surface_stats().totals,
        }
    }
}

fn report(args: Args, a: &Snap, b: &Snap) -> String {
    let wall = b.at.duration_since(a.at).as_secs_f64();
    let per_s = |x: u64, y: u64| y.saturating_sub(x) as f64 / wall;
    let presents = per_s(a.counts.presents, b.counts.presents);
    let main_ms_per_s = (b.main_ns - a.main_ns) / 1e6 / wall;
    let kind = match args.kind { Kind::Dots => "dots", Kind::Rotate => "rotate", Kind::Layer => "layer" };
    format!(
        concat!(
            "{{\"kind\":\"{}\",\"spinners\":{},\"fps\":{},\"seconds\":{:.3},",
            "\"main_cpu_pct\":{:.3},\"total_cpu_pct\":{:.3},\"main_us_per_present\":{},",
            "\"presents_per_s\":{:.2},\"redraws_per_s\":{:.2},\"loop_turns_per_s\":{:.2},\"failed_acquires_per_s\":{:.2},",
            "\"idle_wakeups_per_s\":{:.2},\"interrupt_wakeups_per_s\":{:.2},\"billed_energy_mw\":{:.3},",
            "\"instructions_per_s\":{:.0},\"cycles_per_s\":{:.0},\"timed_late_ms\":{},\"turns_by_cause_per_s\":{}}}"
        ),
        kind, args.spinners, args.fps, wall,
        main_ms_per_s / 10.0, (b.task_ns - a.task_ns) / 1e7 / wall,
        if presents > 0.0 { format!("{:.1}", main_ms_per_s * 1e3 / presents) } else { "null".into() },
        presents, per_s(a.counts.redraws, b.counts.redraws), per_s(a.counts.turns, b.counts.turns),
        per_s(a.counts.failed(), b.counts.failed()),
        per_s(a.idle_wakeups, b.idle_wakeups), per_s(a.interrupt_wakeups, b.interrupt_wakeups),
        per_s(a.billed_energy_nj, b.billed_energy_nj) / 1e6,
        per_s(a.instructions, b.instructions), per_s(a.cycles, b.cycles),
        timed_late_ms(&a.counts, &b.counts),
        causes(&a.counts, &b.counts, wall),
    )
}

fn timed_late_ms(a: &SurfaceCounts, b: &SurfaceCounts) -> String {
    let wakes = b.timed_wakes.saturating_sub(a.timed_wakes);
    if wakes == 0 {
        return "null".into();
    }
    format!("{:.2}", b.timed_late_us.saturating_sub(a.timed_late_us) as f64 / wakes as f64 / 1e3)
}

fn causes(a: &SurfaceCounts, b: &SurfaceCounts, wall: f64) -> String {
    let rows = [
        ("deadline", a.wakes, b.wakes),
        ("input", a.input_turns, b.input_turns),
        ("redraw", a.redraw_turns, b.redraw_turns),
        ("window", a.window_turns, b.window_turns),
        ("tick", a.tick_turns, b.tick_turns),
        ("wake", a.wake_turns, b.wake_turns),
        ("device", a.device_turns, b.device_turns),
        ("empty", a.empty_turns, b.empty_turns),
    ];
    let fields: Vec<String> = rows.iter().map(|(k, x, y)| format!("\"{k}\":{:.2}", y.saturating_sub(*x) as f64 / wall)).collect();
    format!("{{{}}}", fields.join(","))
}

fn rusage() -> libc::rusage_info_v4 {
    // SAFETY: an all-zero rusage_info_v4 is a valid value of a plain C struct of integers.
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer is a rusage_info_v4, the struct RUSAGE_INFO_V4 fills, for this process.
    let rc = unsafe { libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut info).cast()) };
    assert_eq!(rc, 0, "proc_pid_rusage failed");
    info
}

#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
}

fn timebase() -> f64 {
    let mut info = Timebase { numer: 0, denom: 0 };
    // SAFETY: writes the timebase into a local struct laid out as mach_timebase_info_data_t.
    unsafe { mach_timebase_info(&mut info) };
    f64::from(info.numer) / f64::from(info.denom)
}

fn thread_ns(thread: libc::mach_port_t) -> f64 {
    // SAFETY: an all-zero thread_basic_info is a valid value of a plain C struct of integers.
    let mut info: libc::thread_basic_info = unsafe { std::mem::zeroed() };
    let mut count = libc::THREAD_BASIC_INFO_COUNT;
    // SAFETY: the buffer is a thread_basic_info and count its size in natural_t, as
    // THREAD_BASIC_INFO expects; the port names a thread of this process that outlives it.
    let rc = unsafe { libc::thread_info(thread, libc::THREAD_BASIC_INFO as u32, (&raw mut info).cast(), &mut count) };
    assert_eq!(rc, 0, "thread_info failed");
    let us = |t: libc::time_value_t| f64::from(t.seconds) * 1e6 + f64::from(t.microseconds);
    (us(info.user_time) + us(info.system_time)) * 1e3
}

#[repr(transparent)]
#[derive(Clone, Copy)]
struct CgColor(*const c_void);

// SAFETY: a CGColorRef, which the Objective-C runtime encodes as a pointer to an opaque struct.
unsafe impl Encode for CgColor {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameRateRange {
    minimum: f32,
    maximum: f32,
    preferred: f32,
}

// SAFETY: matches CAFrameRateRange: three floats.
unsafe impl Encode for FrameRateRange {
    const ENCODING: Encoding = Encoding::Struct("CAFrameRateRange", &[Encoding::Float, Encoding::Float, Encoding::Float]);
}

fn class(name: &std::ffi::CStr) -> &'static AnyClass {
    AnyClass::get(name).unwrap_or_else(|| panic!("no class {name:?}"))
}

fn add_layers(window: &WindowHandle, args: Args) {
    let added = window.with_raw_handle(|handle| {
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else { panic!("not an AppKit window") };
        let view = handle.ns_view.as_ptr().cast::<AnyObject>();
        // SAFETY: on_ready runs on the main thread inside AppKit's run loop; the view is the
        // window's live content view, and every message below is sent to a class or object
        // that answers it with the argument and return types given.
        unsafe {
            let host: *mut AnyObject = msg_send![view, layer];
            assert!(!host.is_null(), "the view has no layer");
            let color: *mut AnyObject = msg_send![class(c"NSColor"), colorWithSRGBRed: 0.9f64, green: 0.9f64, blue: 0.9f64, alpha: 1.0f64 / 255.0];
            let color: CgColor = msg_send![color, CGColor];
            let path = NSString::from_str("transform.rotation.z");
            let key = NSString::from_str("spin");
            for i in 0..args.spinners {
                let layer: Retained<AnyObject> = msg_send![class(c"CALayer"), layer];
                let y = f64::from(PAD) + i as f64 * f64::from(ROW_H);
                let frame = CGRect::new(CGPoint::new(f64::from(PAD), y), CGSize::new(f64::from(LEAD), f64::from(LEAD)));
                let _: () = msg_send![&*layer, setFrame: frame];
                let _: () = msg_send![&*layer, setCornerRadius: 3.0f64];
                let _: () = msg_send![&*layer, setBackgroundColor: color];
                let anim: Retained<AnyObject> = msg_send![class(c"CABasicAnimation"), animationWithKeyPath: &*path];
                let from: Retained<AnyObject> = msg_send![class(c"NSNumber"), numberWithDouble: 0.0f64];
                let to: Retained<AnyObject> = msg_send![class(c"NSNumber"), numberWithDouble: std::f64::consts::TAU];
                let _: () = msg_send![&*anim, setFromValue: &*from];
                let _: () = msg_send![&*anim, setToValue: &*to];
                let _: () = msg_send![&*anim, setDuration: 1.0f64];
                let _: () = msg_send![&*anim, setRepeatCount: f32::INFINITY];
                let _: () = msg_send![&*anim, setRemovedOnCompletion: Bool::NO];
                if args.fps > 0.0 {
                    let range = FrameRateRange { minimum: args.fps, maximum: args.fps, preferred: args.fps };
                    let _: () = msg_send![&*anim, setPreferredFrameRateRange: range];
                }
                let _: () = msg_send![&*layer, addAnimation: &*anim, forKey: &*key];
                let _: () = msg_send![host, addSublayer: &*layer];
            }
        }
    });
    if let Err(e) = added {
        panic!("no window for the layers: {e}");
    }
}
