#![allow(unsafe_code)]

use rune::time::{Instant, SystemTime};
#[cfg(target_vendor = "apple")]
use std::time::{Duration, UNIX_EPOCH};

pub fn wall_of(at: Instant) -> SystemTime {
    let (now, wall) = (rune::time::now(), rune::time::system_now());
    if at <= now { wall - (now - at) } else { wall + (at - now) }
}

pub fn since_start_ms(at: SystemTime) -> Option<f64> {
    let start = process_start()?;
    Some(at.duration_since(start).ok()?.as_secs_f64() * 1000.0)
}

#[cfg(target_vendor = "apple")]
pub fn process_start() -> Option<SystemTime> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, std::process::id() as libc::c_int];
    let mut size: libc::size_t = 0;
    // SAFETY: a null buffer asks sysctl for the size of this process's `kinfo_proc`.
    let asked = unsafe { libc::sysctl(mib.as_mut_ptr(), 4, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) };
    if asked != 0 || size < 16 { return None; }
    let mut buf = vec![0u64; size.div_ceil(8)];
    // SAFETY: `buf` holds `size` bytes, 8-byte aligned, which sysctl fills with a `kinfo_proc`.
    let read = unsafe { libc::sysctl(mib.as_mut_ptr(), 4, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    if read != 0 { return None; }
    // SAFETY: `kinfo_proc` starts with `extern_proc`, whose first member is a union holding
    // `p_starttime`, a `timeval` (`time_t` seconds, then `suseconds_t` microseconds).
    let start = unsafe { std::ptr::read(buf.as_ptr().cast::<libc::timeval>()) };
    Some(UNIX_EPOCH + Duration::new(start.tv_sec as u64, start.tv_usec as u32 * 1000))
}

#[cfg(not(target_vendor = "apple"))]
pub fn process_start() -> Option<SystemTime> { None }

#[cfg(target_vendor = "apple")]
#[repr(C, packed(4))]
#[derive(Default)]
struct TaskVmInfo {
    virtual_size: u64,
    region_count: i32,
    page_size: i32,
    resident_size: u64,
    resident_size_peak: u64,
    device: u64,
    device_peak: u64,
    internal: u64,
    internal_peak: u64,
    external: u64,
    external_peak: u64,
    reusable: u64,
    reusable_peak: u64,
    purgeable_volatile_pmap: u64,
    purgeable_volatile_resident: u64,
    purgeable_volatile_virtual: u64,
    compressed: u64,
    compressed_peak: u64,
    compressed_lifetime: u64,
    phys_footprint: u64,
    min_address: u64,
    max_address: u64,
    ledger_phys_footprint_peak: i64,
    ledger_purgeable_nonvolatile: i64,
    ledger_purgeable_nonvolatile_compressed: i64,
    ledger_purgeable_volatile: i64,
    ledger_purgeable_volatile_compressed: i64,
    ledger_tag_network_nonvolatile: i64,
    ledger_tag_network_nonvolatile_compressed: i64,
    ledger_tag_network_volatile: i64,
    ledger_tag_network_volatile_compressed: i64,
    ledger_tag_media_footprint: i64,
    ledger_tag_media_footprint_compressed: i64,
    ledger_tag_media_nofootprint: i64,
    ledger_tag_media_nofootprint_compressed: i64,
    ledger_tag_graphics_footprint: i64,
    ledger_tag_graphics_footprint_compressed: i64,
    ledger_tag_graphics_nofootprint: i64,
    ledger_tag_graphics_nofootprint_compressed: i64,
    ledger_tag_neural_footprint: i64,
    ledger_tag_neural_footprint_compressed: i64,
    ledger_tag_neural_nofootprint: i64,
    ledger_tag_neural_nofootprint_compressed: i64,
}

#[cfg(target_vendor = "apple")]
const TASK_VM_INFO: libc::task_flavor_t = 22;

// SAFETY: libSystem exports the task's own port as `mach_task_self_`, set before `main` runs.
#[cfg(target_vendor = "apple")]
unsafe extern "C" {
    static mach_task_self_: libc::mach_port_t;
}

#[cfg(target_vendor = "apple")]
const NATURALS: usize = std::mem::size_of::<TaskVmInfo>() / std::mem::size_of::<libc::natural_t>();

#[cfg(target_vendor = "apple")]
fn vm_info() -> Option<(TaskVmInfo, usize)> {
    let mut info = TaskVmInfo::default();
    let mut count = NATURALS as libc::mach_msg_type_number_t;
    // SAFETY: `info` is a `task_vm_info` through `ledger_tag_neural_nofootprint_compressed`,
    // all of revision 3 (TASK_VM_INFO_REV3_COUNT naturals, the least the kernel fills revision
    // 3's ledgers for), and `count` says how many naturals it holds; the kernel fills at most
    // that many and answers how many it filled.
    let status = unsafe { libc::task_info(mach_task_self_, TASK_VM_INFO, (&mut info as *mut TaskVmInfo).cast(), &mut count) };
    (status == libc::KERN_SUCCESS).then_some((info, count as usize))
}

#[cfg(target_vendor = "apple")]
pub fn footprint_bytes() -> Option<u64> {
    vm_info().map(|(info, _)| info.phys_footprint)
}

#[cfg(not(target_vendor = "apple"))]
pub fn footprint_bytes() -> Option<u64> { None }

const MIB: f64 = 1024.0 * 1024.0;

pub fn footprint_mib() -> f64 { footprint_bytes().map_or(f64::NAN, |b| b as f64 / MIB) }

#[cfg(target_vendor = "apple")]
#[repr(C)]
#[derive(Default)]
struct MallocStatistics {
    blocks_in_use: libc::c_uint,
    size_in_use: libc::size_t,
    max_size_in_use: libc::size_t,
    size_allocated: libc::size_t,
}

#[cfg(target_vendor = "apple")]
#[repr(C, packed(4))]
#[derive(Default)]
struct RegionInfo {
    protection: libc::c_int,
    user_tag: libc::c_uint,
    pages_resident: libc::c_uint,
    pages_shared_now_private: libc::c_uint,
    pages_swapped_out: libc::c_uint,
    pages_dirtied: libc::c_uint,
    ref_count: libc::c_uint,
    shadow_depth: libc::c_ushort,
    external_pager: libc::c_uchar,
    share_mode: libc::c_uchar,
    pages_reusable: libc::c_uint,
}

#[cfg(target_vendor = "apple")]
const VM_REGION_EXTENDED_INFO: libc::c_int = 13;

#[cfg(target_vendor = "apple")]
unsafe extern "C" {
    fn malloc_zone_statistics(zone: *mut libc::c_void, stats: *mut MallocStatistics);
    fn mach_vm_region(task: libc::mach_port_t, address: *mut u64, size: *mut u64, flavor: libc::c_int, info: *mut libc::c_int, count: *mut libc::mach_msg_type_number_t, object: *mut libc::mach_port_t) -> libc::kern_return_t;
}

#[cfg(target_vendor = "apple")]
fn dirty_by_tag(page: u64) -> Vec<(u32, u64)> {
    let mut tags: Vec<(u32, u64)> = Vec::new();
    let mut address = 0u64;
    loop {
        let mut size = 0u64;
        let mut info = RegionInfo::default();
        let mut count = (std::mem::size_of::<RegionInfo>() / std::mem::size_of::<libc::natural_t>()) as libc::mach_msg_type_number_t;
        let mut object: libc::mach_port_t = 0;
        // SAFETY: `info` is a `vm_region_extended_info` of `count` naturals, the flavor's layout;
        // `address` and `size` are in-out values the kernel moves to the next region at or after
        // `address`. A region's object name is always null, so there is no port to release.
        let status = unsafe { mach_vm_region(mach_task_self_, &mut address, &mut size, VM_REGION_EXTENDED_INFO, (&mut info as *mut RegionInfo).cast(), &mut count, &mut object) };
        if status != libc::KERN_SUCCESS { break; }
        let bytes = (u64::from(info.pages_dirtied) + u64::from(info.pages_swapped_out)) * page;
        let tag = info.user_tag;
        match tags.iter_mut().find(|(t, _)| *t == tag) {
            Some((_, total)) => *total += bytes,
            None => tags.push((tag, bytes)),
        }
        address = address.saturating_add(size.max(1));
    }
    tags.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
    tags
}

#[cfg(target_vendor = "apple")]
pub fn graphics_mib() -> f64 {
    match vm_info() {
        Some((info, filled)) if filled >= NATURALS => (info.ledger_tag_graphics_footprint.max(0) + info.ledger_tag_graphics_footprint_compressed.max(0)) as f64 / MIB,
        _ => f64::NAN,
    }
}

#[cfg(not(target_vendor = "apple"))]
pub fn graphics_mib() -> f64 { f64::NAN }

#[cfg(target_vendor = "apple")]
pub fn memory_split() -> String {
    let Some((info, filled)) = vm_info() else { return " split=unavailable".into() };
    let mib = |bytes: u64| bytes as f64 / MIB;
    let mut out = format!(" internal_mib={:.2} compressed_mib={:.2} external_mib={:.2}", mib(info.internal), mib(info.compressed), mib(info.external));
    if filled >= NATURALS {
        let graphics = info.ledger_tag_graphics_footprint.max(0) + info.ledger_tag_graphics_footprint_compressed.max(0);
        let media = info.ledger_tag_media_footprint.max(0) + info.ledger_tag_media_footprint_compressed.max(0);
        let purgeable = info.ledger_purgeable_nonvolatile.max(0) + info.ledger_purgeable_nonvolatile_compressed.max(0);
        out += &format!(" graphics_mib={:.2} media_mib={:.2} purgeable_nonvolatile_mib={:.2}", mib(graphics as u64), mib(media as u64), mib(purgeable as u64));
    }
    let mut malloc = MallocStatistics::default();
    // SAFETY: a null zone asks for every zone's totals, written into `malloc`.
    unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut malloc) };
    out += &format!(" malloc_mib={:.2}", mib(malloc.size_in_use as u64));
    let page = u64::try_from(info.page_size).unwrap_or(16384);
    let tags: Vec<String> = dirty_by_tag(page).into_iter().filter(|&(_, bytes)| bytes >= 1 << 19).take(8)
        .map(|(tag, bytes)| format!("{tag}:{:.1}", mib(bytes))).collect();
    out += &format!(" dirty_by_tag_mib={}", tags.join(","));
    out
}

#[cfg(not(target_vendor = "apple"))]
pub fn memory_split() -> String { String::new() }
