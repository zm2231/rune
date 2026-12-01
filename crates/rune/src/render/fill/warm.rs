use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::*;
use crate::text::{Fill, QueuedFill};

#[cfg(test)]
#[path = "warm_tests.rs"]
mod tests;

static STARTED: AtomicBool = AtomicBool::new(false);

impl Renderer {
    pub(crate) fn warm_fill(&self, gpu: &Gpu) {
        if !claims(&STARTED, gpu.software, matches!(self.uber, variant::Uber::Windfoil { .. })) {
            return;
        }
        let (adapter, format) = (gpu.adapter.clone(), self.format);
        let spawned = std::thread::Builder::new().name("rune-fill-warm".into()).spawn(move || {
            #[cfg(target_os = "windows")]
            let start = crate::time::now();
            match Self::warm_fill_on(&adapter, format) {
                Ok(()) => {
                    crate::marks::mark("render.fill.warmed");
                    #[cfg(target_os = "windows")]
                    crate::platform::win32::gpu_step(|| 0, || {
                        format!("text fill warmed on a device of its own in {:.1}ms", crate::time::now().saturating_duration_since(start).as_secs_f64() * 1e3)
                    });
                }
                Err(why) => eprintln!("rune: the text fill couldn't be warmed ({why}); a renderer's first fill compiles it"),
            }
        });
        if let Err(error) = spawned { eprintln!("rune: no thread to warm the text fill on: {error}"); }
    }
}

impl Renderer {
    /// Draws one atlas fill with the pipeline a `format` renderer fills with, on a new device on
    /// `adapter`, and waits for the GPU to finish it: what a window's first present starts on a
    /// software adapter, for diagnostics.
    #[doc(hidden)]
    pub fn warm_fill_on(adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> Result<(), String> {
        let (device, queue) = Gpu::create_device_serialized(adapter, wgpu::Features::empty())?;
        let failed = Arc::new(Mutex::new(None::<String>));
        let seen = failed.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            seen.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| error.to_string());
        }));
        let (drawn, errors) = rune_gpu::health::with_error_scopes(&device, || draw(&device, &queue, format));
        drawn?;
        if let Some(error) = errors.internal.or(errors.memory).or(errors.validation) {
            return Err(error.to_string());
        }
        rune_gpu::health::poll(&device, wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        match failed.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn claims(started: &AtomicBool, software: bool, windfoil: bool) -> bool {
    software && windfoil && !started.swap(true, Ordering::AcqRel)
}

fn draw(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<(), String> {
    let globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fill warm globals"),
        size: u64::from(device.limits().min_uniform_buffer_offset_alignment).max(std::mem::size_of::<Globals>() as u64) + 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let page = Renderer::atlas_texture(device, true, ATLAS_START_ROWS);
    let globals_data = Globals { viewport: [page.width() as f32, page.height() as f32], pad: [0.0; 2], flags: [0.0; 4] };
    queue.write_buffer(&globals, 0, bytemuck::bytes_of(&globals_data));
    let stand_in = Renderer::image_texture(device, 1, 1);
    let outlines = Renderer::outline_texture(device, outlines::MIN_ROWS);
    let made = Mutex::new(None);
    let with = |layout: &wgpu::PipelineLayout, bind_layout: &wgpu::BindGroupLayout, shader: &dxbc::Shaders| {
        let pass = FillPass::new(device, layout, shader, FillBindings { layout: bind_layout, globals: &globals, outlines: &outlines, stand_in: &stand_in });
        *made.lock().unwrap_or_else(|e| e.into_inner()) = Some(pass);
    };
    Renderer::build_windfoil(device, format, "vs", &with)?;
    let mut pass = made.into_inner().unwrap_or_else(|e| e.into_inner()).ok_or("the fill pass wasn't made")?;
    let mask = QueuedFill { rect: [8, 8, 16, 16], fill: Fill { record: 0, hint: 0, scale: 0.01, radius: 0.0, pen: [2.0, 12.0], coverage: 0 } };
    pass.instances.ensure(device, 1);
    queue.write_buffer(pass.instances.buffer(), 0, bytemuck::bytes_of(&instance(&mask)));
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fill warm") });
    pass.encode(&mut encoder, &[(&page, 0..1)]);
    queue.submit([encoder.finish()]);
    Ok(())
}
