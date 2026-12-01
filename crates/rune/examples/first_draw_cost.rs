//! Which first frame costs a software GPU seconds: a window's frame with no text, then an
//! overlay's text on the same device, as overlay-lab's overlay-stall draws them, in the format
//! their surfaces have. Each line times the CPU's part (upload, encode, submit) and how long the
//! GPU then takes to finish the frame.
//!
//! Text is drawn two ways: with masks rasterized on the CPU and uploaded (`cpu masks`), and with
//! masks the renderer fills into a fresh atlas page on the GPU (`gpu fill`), as a window's or an
//! overlay's renderer does once it is attached to its runtime's text.
//!
//! Run with `--profile perf` (never opens a window):
//! ```sh
//! WGPU_ADAPTER_NAME="Microsoft Basic Render Driver" cargo run --profile perf -p rune --example first_draw_cost
//! ```
//!
//! The window's renderer draws its bar twice, then again once the pipelines it builds on threads
//! have settled (`FIRST_DRAW_SETTLE_MS`, default 1000). Then, with `FIRST_DRAW_MODE`:
//! - `window` (default): the window's renderer draws the overlay's text itself, first with CPU
//!   masks and then with a GPU fill, then a second renderer on the same device draws it as an
//!   overlay would;
//! - `overlay`: only the second renderer draws the text, as overlay-stall's overlay does;
//! - `side`: a renderer on a wgpu device of its own (on Direct3D 12, the same native device with a
//!   queue of its own) draws the text with a GPU fill first, while the window's renderer goes on
//!   drawing its bar and the longest of those frames is printed (at most 2000 frames, said when it
//!   stops there);
//!   then the second renderer draws the text;
//! - `warmed`: `Renderer::warm_fill_on` draws one fill on a device of its own, the draw a window's
//!   first present starts on a software adapter (called directly here, not through a present),
//!   while the window's renderer goes on drawing its bar; then the second renderer draws the text.

use std::time::Duration;

use rune::render::{Gpu, Offscreen, Renderer};
use rune::time::Instant;
use rune::{Color, Cx, El, Env, Runtime, el, text};

const W: u32 = 420;
const H: u32 = 200;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const CAP: u32 = 2000;

#[derive(Clone, Copy)]
enum Scene {
    Bar,
    Words,
    Filled,
}

fn view(scene: &Scene, _: &mut Cx<Scene>) -> El {
    match scene {
        Scene::Bar => el().w_full().h_full().fill(Color { r: 0.02, g: 0.03, b: 0.04, a: 1.0 })
            .child(el().size(40.0, 40.0).radius(8.0).fill(Color { r: 0.2, g: 0.6, b: 1.0, a: 1.0 }).pin(Some(40.0), Some(80.0), None, None)),
        Scene::Words | Scene::Filled => el().padding(12.0).radius(16.0).fill(Color { r: 0.1, g: 0.12, b: 0.16, a: 0.95 })
            .child(text("overlay").color(Color::WHITE)),
    }
}

fn ms(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() * 1e3
}

struct Probe {
    renderer: Renderer,
    target: Offscreen,
    runtimes: [Runtime<Scene>; 3],
}

impl Probe {
    fn new(gpu: &Gpu, what: &str) -> Probe {
        let start = rune::time::now();
        let renderer = Renderer::new(&gpu.device, FORMAT);
        println!("first-draw {what:<48} made in {:.1} ms", ms(start, rune::time::now()));
        let runtime = |scene| Runtime::new(scene, view, (W as f32, H as f32), Env::new(true, 1.0));
        let mut filled = runtime(Scene::Filled);
        renderer.attach_text(&mut filled.text.atlas);
        Probe { renderer, target: Offscreen::with_format(&gpu.device, W, H, FORMAT), runtimes: [runtime(Scene::Bar), runtime(Scene::Words), filled] }
    }

    fn submit(&mut self, gpu: &Gpu, scene: Scene) -> (f64, Instant) {
        let Probe { renderer, target, runtimes } = self;
        let rt = &mut runtimes[scene as usize];
        rt.frame(0.0);
        let start = rune::time::now();
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, target, rt);
        let submitted = rune::time::now();
        (ms(start, submitted), submitted)
    }

    fn frame(&mut self, gpu: &Gpu, scene: Scene, step: &str) {
        let (cpu, submitted) = self.submit(gpu, scene);
        wait(gpu, step, cpu, submitted);
    }
}

fn wait(gpu: &Gpu, step: &str, cpu: f64, submitted: Instant) {
    match gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
        Ok(_) => println!("first-draw {step:<48} cpu {cpu:>8.1} ms  gpu {:>8.1} ms", ms(submitted, rune::time::now())),
        Err(error) => println!("first-draw {step:<48} cpu {cpu:>8.1} ms  gpu wait failed: {error}"),
    }
}

fn side(gpu: &Gpu, window: &mut Probe) {
    let side_gpu = Gpu::headless();
    let mut warm = Probe::new(&side_gpu, "side renderer, own wgpu device");
    let (cpu, submitted) = warm.submit(&side_gpu, Scene::Filled);
    bars_while(gpu, window, "window: bars while the side text runs", || !matches!(side_gpu.device.poll(wgpu::PollType::Poll), Ok(wgpu::PollStatus::QueueEmpty)));
    wait(&side_gpu, "side: text, gpu fill, from its submit", cpu, submitted);
}

fn warmed(gpu: &Gpu, window: &mut Probe) {
    let adapter = gpu.adapter.clone();
    let start = rune::time::now();
    let warming = std::thread::spawn(move || Renderer::warm_fill_on(&adapter, FORMAT));
    bars_while(gpu, window, "window: bars while the fill warms", || !warming.is_finished());
    let took = ms(start, rune::time::now());
    match warming.join() {
        Ok(Ok(())) => println!("first-draw {:<48} done in {took:.1} ms", "fill warmed on a device of its own"),
        Ok(Err(why)) => println!("first-draw {:<48} failed after {took:.1} ms: {why}", "fill warmed on a device of its own"),
        Err(_) => println!("first-draw {:<48} panicked", "fill warmed on a device of its own"),
    }
}

fn bars_while(gpu: &Gpu, window: &mut Probe, label: &str, running: impl Fn() -> bool) {
    let (mut frames, mut worst) = (0_u32, 0.0_f64);
    while running() && frames < CAP {
        let (bar_cpu, bar_submitted) = window.submit(gpu, Scene::Bar);
        let took = match gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
            Ok(_) => bar_cpu + ms(bar_submitted, rune::time::now()),
            Err(_) => f64::NAN,
        };
        worst = worst.max(took);
        frames += 1;
        std::thread::sleep(Duration::from_millis(8));
    }
    let capped = if frames == CAP && running() { ", stopped at the cap with it still running" } else { "" };
    println!("first-draw {label:<48} {frames} frames, longest {worst:.1} ms{capped}");
}

fn main() {
    let settle = rune::env::var("FIRST_DRAW_SETTLE_MS").and_then(|v| v.parse().ok()).unwrap_or(1000);
    let mode = rune::env::var("FIRST_DRAW_MODE").unwrap_or_else(|| "window".to_owned());
    let gpu = Gpu::headless();
    let info = gpu.adapter.get_info();
    println!("first-draw adapter {:?} {} ({:?}), mode {mode}", info.backend, info.name, info.device_type);

    let mut window = Probe::new(&gpu, "window renderer");
    window.frame(&gpu, Scene::Bar, "window: bar, first frame");
    window.frame(&gpu, Scene::Bar, "window: bar, second frame");
    std::thread::sleep(Duration::from_millis(settle));
    window.frame(&gpu, Scene::Bar, "window: bar, pipelines settled");

    match mode.as_str() {
        "window" => {
            window.frame(&gpu, Scene::Words, "window: text, cpu masks, first time");
            window.frame(&gpu, Scene::Words, "window: text, cpu masks, again");
            window.frame(&gpu, Scene::Filled, "window: text, gpu fill, first time");
            window.frame(&gpu, Scene::Filled, "window: text, gpu fill, again");
        }
        "side" => side(&gpu, &mut window),
        "warmed" => warmed(&gpu, &mut window),
        _ => {}
    }

    let mut overlay = Probe::new(&gpu, "overlay renderer, same device");
    overlay.frame(&gpu, Scene::Filled, "overlay: text, gpu fill, first frame");
    overlay.frame(&gpu, Scene::Filled, "overlay: text, gpu fill, second frame");
    window.frame(&gpu, Scene::Bar, "window: bar, last");
}
