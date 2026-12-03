use std::sync::Mutex;
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::ID3D12Device5;
use windows::core::Interface;

struct Plan {
    after: Duration,
    left: u32,
}

static PLAN: Mutex<Option<Option<Plan>>> = Mutex::new(None);

fn plan_from(after: Option<&str>, times: Option<&str>) -> Option<Plan> {
    let after = after?.trim().parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0)?;
    let left = times.map_or(Some(1), |t| t.trim().parse::<u32>().ok())?;
    Some(Plan { after: Duration::from_secs_f64(after), left })
}

fn take_one(plan: &mut Option<Plan>) -> Option<Duration> {
    let plan = plan.as_mut().filter(|p| p.left > 0)?;
    plan.left -= 1;
    Some(plan.after)
}

#[allow(unsafe_code)]
pub(crate) fn arm(device: &wgpu::Device) {
    let after = {
        let mut plan = PLAN.lock().unwrap_or_else(|e| e.into_inner());
        let plan = plan.get_or_insert_with(|| {
            plan_from(rune_core::env::var("RUNE_LOSE_GPU_AFTER").as_deref(), rune_core::env::var("RUNE_LOSE_GPU_TIMES").as_deref())
        });
        take_one(plan)
    };
    let Some(after) = after else { return };
    // SAFETY: the raw device is only cloned (AddRef) here.
    let Some(raw) = (unsafe { device.as_hal::<wgpu::hal::api::Dx12>() }).map(|d| d.raw_device().clone()) else { return };
    let Ok(raw) = raw.cast::<ID3D12Device5>() else {
        eprintln!("rune: RUNE_LOSE_GPU_AFTER needs ID3D12Device5; this device won't be removed");
        return;
    };
    let spawned = std::thread::Builder::new().name("rune-gpu-drill".into()).spawn(move || {
        std::thread::sleep(after);
        let t = crate::tooling::process_age().map_or(-1.0, |age| age.as_secs_f64());
        eprintln!("rune: RUNE_LOSE_GPU_AFTER removes a GPU device {:.3} s after it was made, at t={t:.3}s", after.as_secs_f64());
        // SAFETY: RemoveDevice puts a live device in the removed state, as a driver reset does.
        unsafe { raw.RemoveDevice() };
    });
    if let Err(error) = spawned {
        eprintln!("rune: RUNE_LOSE_GPU_AFTER couldn't start its thread: {error}");
    }
}
