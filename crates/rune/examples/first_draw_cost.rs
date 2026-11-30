//! What a renderer's first frames cost the GPU, step by step, to tell a cost each renderer pays
//! from one each device or queue pays, and the first run of a pipeline from the first use of a
//! texture. Each line times the CPU's part (upload, encode, submit) and how long the GPU then
//! takes to finish the frame.
//!
//! Run with `--profile perf` (never opens a window):
//! ```sh
//! WGPU_ADAPTER_NAME="Microsoft Basic Render Driver" cargo run --profile perf -p rune --example first_draw_cost
//! ```
//!
//! Each renderer draws into a target of its own and keeps one runtime per scene, so a frame after
//! its first uploads no glyphs again. Renderer a, once warm, draws new words twice, with their glyph
//! upload and then without, on pipelines that have run already. Renderer c draws a rect
//! with no text before its first text. `FIRST_DRAW_SETTLE_MS`
//! (default 3000) is how long renderer d waits between a clear-only frame, which starts the
//! pipelines it builds on threads, and its first drawn frame. Renderers e and f are on wgpu
//! devices of their own. On Direct3D 12 these share the process's one native device per adapter,
//! each with a queue of its own. While f's first frame runs on its queue, renderer a draws on the
//! first device, to show whether that frame holds another queue's work.

use std::time::Duration;

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Color, Cx, El, Env, Runtime, el, text};

const W: u32 = 640;
const H: u32 = 360;

#[derive(Clone, Copy)]
enum Scene {
    Clear,
    Rect,
    Pill,
    Words,
}

fn view(scene: &Scene, _: &mut Cx<Scene>) -> El {
    let card = Color { r: 0.1, g: 0.12, b: 0.16, a: 0.95 };
    match scene {
        Scene::Clear => el().w_full().h_full(),
        Scene::Rect => el().w_full().h_full().padding(40.0).child(el().size(200.0, 60.0).fill(card)),
        Scene::Pill => el().w_full().h_full().padding(40.0).child(
            el().padding(16.0).radius(16.0).shadow(4.0, 12.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 })
                .fill(card)
                .child(text("first draw").color(Color::WHITE)),
        ),
        Scene::Words => el().w_full().h_full().padding(40.0).child(
            el().padding(16.0).radius(16.0).shadow(4.0, 12.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 })
                .fill(card)
                .child(text("Quick zephyrs blow, vexing daft Jim: 0123456789").color(Color::WHITE)),
        ),
    }
}

fn ms(from: rune::time::Instant, to: rune::time::Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() * 1e3
}

struct Probe {
    renderer: Renderer,
    target: Offscreen,
    runtimes: [Runtime<Scene>; 4],
}

impl Probe {
    fn new(gpu: &Gpu, what: &str) -> Probe {
        let start = rune::time::now();
        let renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        println!("first-draw {what:<44} made in {:.1} ms", ms(start, rune::time::now()));
        let runtime = |scene| Runtime::new(scene, view, (W as f32, H as f32), Env::new(true, 1.0));
        Probe {
            renderer,
            target: Offscreen::with_format(&gpu.device, W, H, OFFSCREEN_FORMAT),
            runtimes: [runtime(Scene::Clear), runtime(Scene::Rect), runtime(Scene::Pill), runtime(Scene::Words)],
        }
    }

    fn submit(&mut self, gpu: &Gpu, scene: Scene, other: Option<&Offscreen>) -> (f64, rune::time::Instant) {
        let Probe { renderer, target, runtimes } = self;
        let rt = &mut runtimes[scene as usize];
        rt.frame(0.0);
        let start = rune::time::now();
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, other.unwrap_or(target), rt);
        let submitted = rune::time::now();
        (ms(start, submitted), submitted)
    }

    fn frame(&mut self, gpu: &Gpu, scene: Scene, step: &str) {
        let (cpu, submitted) = self.submit(gpu, scene, None);
        wait(gpu, step, cpu, submitted);
    }
}

fn wait(gpu: &Gpu, step: &str, cpu: f64, submitted: rune::time::Instant) {
    match gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
        Ok(_) => println!("first-draw {step:<44} cpu {cpu:>8.1} ms  gpu {:>8.1} ms", ms(submitted, rune::time::now())),
        Err(error) => println!("first-draw {step:<44} cpu {cpu:>8.1} ms  gpu wait failed: {error}"),
    }
}

fn main() {
    let settle = rune::env::var("FIRST_DRAW_SETTLE_MS").and_then(|v| v.parse().ok()).unwrap_or(3000);
    let gpu = Gpu::headless();
    let info = gpu.adapter.get_info();
    println!("first-draw adapter {:?} {} ({:?})", info.backend, info.name, info.device_type);

    let mut a = Probe::new(&gpu, "renderer a");
    a.frame(&gpu, Scene::Pill, "a: first frame");
    a.frame(&gpu, Scene::Pill, "a: second frame");
    let fresh = Offscreen::with_format(&gpu.device, W, H, OFFSCREEN_FORMAT);
    let (cpu, submitted) = a.submit(&gpu, Scene::Pill, Some(&fresh));
    wait(&gpu, "a: into a new target", cpu, submitted);
    a.frame(&gpu, Scene::Words, "a: new words, with their glyph upload");
    a.frame(&gpu, Scene::Words, "a: the same words, no upload");

    let mut b = Probe::new(&gpu, "renderer b, same device");
    b.frame(&gpu, Scene::Pill, "b: first frame");
    b.frame(&gpu, Scene::Pill, "b: second frame");

    let mut c = Probe::new(&gpu, "renderer c, same device");
    c.frame(&gpu, Scene::Clear, "c: first frame, clear only");
    c.frame(&gpu, Scene::Rect, "c: a rect, no text, its first draw");
    c.frame(&gpu, Scene::Pill, "c: then the pill");
    c.frame(&gpu, Scene::Pill, "c: the pill again");

    let mut d = Probe::new(&gpu, "renderer d, same device");
    d.frame(&gpu, Scene::Clear, "d: clear only, starts its pipelines");
    std::thread::sleep(Duration::from_millis(settle));
    d.frame(&gpu, Scene::Pill, "d: the pill, pipelines settled");
    d.frame(&gpu, Scene::Pill, "d: the pill again");

    let second = Gpu::headless();
    let mut e = Probe::new(&second, "renderer e, second wgpu device");
    e.frame(&second, Scene::Pill, "e: first frame, own queue");
    e.frame(&second, Scene::Pill, "e: second frame");

    let third = Gpu::headless();
    let mut f = Probe::new(&third, "renderer f, third wgpu device");
    let (f_cpu, f_submitted) = f.submit(&third, Scene::Pill, None);
    for round in 1..=3 {
        a.frame(&gpu, Scene::Pill, &format!("a: while f's first frame runs, {round}"));
    }
    wait(&third, "f: first frame, from its submit", f_cpu, f_submitted);

    a.frame(&gpu, Scene::Pill, "a: again, last");
}
