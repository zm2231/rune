use crate::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use crate::text::FontSmoothing;
use crate::{Color, Env, Runtime, TextStyle, col, text};

const SIZE: (u32, u32) = (240, 40);

fn view(s: &String, _: &mut crate::Cx<String>) -> crate::El {
    col().w_full().h_full().fill(Color::WHITE).padding(4.0)
        .child(text(s.clone()).font(TextStyle::new(13.0, 400.0)).color(Color::BLACK))
}

fn window(words: &str, smoothing: FontSmoothing) -> Runtime<String> {
    let mut rt = Runtime::new(words.to_string(), view, (SIZE.0 as f32, SIZE.1 as f32), Env::new(false, 1.0));
    rt.core_mut().text.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

const RENDERERS: [fn(&wgpu::Device, wgpu::TextureFormat) -> Renderer; 2] = [Renderer::new, Renderer::new_classic];

fn draw(gpu: &Gpu, renderer: &mut Renderer, rt: &mut Runtime<String>) -> Vec<u8> {
    let target = Offscreen::new(&gpu.device, SIZE.0, SIZE.1);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
    target.read(&gpu.device)
}

fn ink(px: &[u8]) -> usize {
    px.chunks_exact(4).filter(|p| p[0] < 128).count()
}

const SMOOTHINGS: [FontSmoothing; 2] = [FontSmoothing::On, FontSmoothing::WindfoilChromium];

#[test]
fn a_second_renderer_draws_every_glyph_the_first_one_uploaded() {
    let Some(gpu) = Gpu::test_headless() else { return };
    for smoothing in SMOOTHINGS {
        for make in RENDERERS {
            let mut rt = window("Catch me up: brief the person", smoothing);
            let first = draw(&gpu, &mut make(&gpu.device, OFFSCREEN_FORMAT), &mut rt);
            assert!(ink(&first) > 100, "{smoothing:?}: the first renderer draws the text");
            let second = draw(&gpu, &mut make(&gpu.device, OFFSCREEN_FORMAT), &mut rt);
            assert_eq!(ink(&second), ink(&first), "{smoothing:?}: a second renderer draws the same glyphs");
            assert!(second == first, "{smoothing:?}: a second renderer draws the same pixels");
        }
    }
}

#[test]
fn a_renderer_draws_the_glyphs_placed_while_another_renderer_drew_its_runtime() {
    let Some(gpu) = Gpu::test_headless() else { return };
    for smoothing in SMOOTHINGS {
        for make in RENDERERS {
            let mut rt = window("Catch", smoothing);
            let mut window_renderer = make(&gpu.device, OFFSCREEN_FORMAT);
            draw(&gpu, &mut window_renderer, &mut rt);
            rt.update(|s, _| *s = "Catch me up: brief the person".into());
            rt.frame(1.0);
            let other = draw(&gpu, &mut make(&gpu.device, OFFSCREEN_FORMAT), &mut rt);
            let again = draw(&gpu, &mut window_renderer, &mut rt);
            assert!(ink(&other) > 100, "{smoothing:?}: the other renderer draws the new text");
            assert!(again == other, "{smoothing:?}: the window's renderer draws the glyphs the other one uploaded ({} inked pixels against {})", ink(&again), ink(&other));
        }
    }
}

#[test]
fn a_renderer_that_drew_another_runtime_draws_its_own_glyphs_again() {
    let Some(gpu) = Gpu::test_headless() else { return };
    for smoothing in SMOOTHINGS {
        for make in RENDERERS {
            let mut rt = window("Catch me up: brief the person", smoothing);
            let mut other = window("Quick brown foxes jump over lazy dogs", smoothing);
            let mut renderer = make(&gpu.device, OFFSCREEN_FORMAT);
            let before = draw(&gpu, &mut renderer, &mut rt);
            draw(&gpu, &mut renderer, &mut other);
            let after = draw(&gpu, &mut renderer, &mut rt);
            assert!(after == before, "{smoothing:?}: the runtime draws as it did before its renderer drew another ({} inked pixels against {})", ink(&after), ink(&before));
        }
    }
}
