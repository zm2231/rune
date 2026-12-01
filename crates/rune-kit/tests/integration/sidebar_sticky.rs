//! A sidebar's section headers stick to the top of its list while their rows scroll under them.

use rune::runtime::ElementInfo;
use rune::{Cx, El, Env, Runtime, col};
use rune_kit::Kit;
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};

const SECTIONS: [&str; 3] = ["Needs you", "Project", "Projects"];
const ROWS: usize = 6;

fn view(_: &(), _: &mut Cx<()>) -> El {
    let k = Kit::neutral(true);
    let mut sb = Sidebar::new().label("Navigation");
    for (si, name) in SECTIONS.iter().enumerate() {
        let rows = (0..ROWS).map(|ri| SidebarRow::new(format!("{name} {ri}")).subtitle("Answer one question").build(&k).key(format!("row-{si}-{ri}")));
        sb = sb.section(SidebarSection::new(*name).key(format!("sec-{si}")).count(ROWS).rows(rows));
    }
    col().w(260.0).h(320.0).child(sb.build(&k))
}

fn runtime() -> Runtime<()> {
    let mut rt = Runtime::new((), view, (260.0, 320.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn info(rt: &Runtime<()>, path_end: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path_end)).unwrap_or_else(|| panic!("no {path_end}"))
}

fn scroll_to(rt: &mut Runtime<()>, y: f32) {
    let (x, at) = rt.find("sidebar-scroll").expect("the list scrolls");
    let now = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar-list")).map(|e| e.rect[1]).unwrap();
    let top = info(rt, "sidebar-scroll").rect[1];
    rt.wheel(x, at, -(y - (top - now)));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_section_header_stays_at_the_top_until_the_next_one_pushes_it_off() {
    let mut rt = runtime();
    let top = info(&rt, "sidebar-scroll").rect[1];
    let header = |rt: &Runtime<()>, si: usize| info(rt, &format!("sec-{si}/section-header"));
    assert_eq!(header(&rt, 0).stuck, 0.0, "at the top nothing is stuck");

    let row = info(&rt, "row-0-0").rect[3] + 2.0;
    scroll_to(&mut rt, row * 1.5);
    let first = header(&rt, 0);
    assert!(first.stuck > 0.0 && (first.rect[1] - top).abs() < 0.5, "scrolled a row and a half, its header holds the top: {:?} stuck {}", first.rect, first.stuck);

    let second_at = header(&rt, 1).rect[1];
    scroll_to(&mut rt, row * (ROWS as f32 + 1.0) + 8.0);
    let (first, second) = (header(&rt, 0), header(&rt, 1));
    assert!(first.rect[1] + first.rect[3] <= top + 0.5, "the next section pushed the first header off: {:?}", first.rect);
    assert!((second.rect[1] - top).abs() < 0.5 && second.stuck > 0.0, "and its own header holds the top: {:?} (was at {second_at})", second.rect);
}

#[test]
fn rows_stay_clipped_under_a_header_while_the_next_section_pushes_it_off() {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    let Some(gpu) = Gpu::test_headless() else { return };
    fn bright(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::neutral(true);
        let mut sb = Sidebar::new().label("Navigation");
        for (si, name) in SECTIONS.iter().enumerate() {
            let rows = (0..ROWS).map(|ri| col().key(format!("row-{si}-{ri}")).w_full().h(40.0).fill(rune::Color::WHITE));
            sb = sb.section(SidebarSection::new(*name).key(format!("sec-{si}")).rows(rows));
        }
        col().w(260.0).h(320.0).fill(rune::Color::BLACK).child(sb.build(&k))
    }
    let mut rt = Runtime::new((), bright, (260.0, 320.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let top = info(&rt, "sidebar-scroll").rect[1];
    let header = info(&rt, "sec-0/section-header").rect[3];
    let next = info(&rt, "sec-1/section-header").rect[1];
    scroll_to(&mut rt, next - top - header / 2.0);
    let first = info(&rt, "sec-0/section-header");
    assert!(first.rect[1] < top && first.rect[1] + first.rect[3] > top, "the first header is part way out: {:?}", first.rect);
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, 260, 320);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
    let pixels = target.read(&gpu.device);
    let (x, y) = ((first.rect[0] + first.rect[2] * 0.6) as usize, (first.rect[1] + first.rect[3] - 4.0) as usize);
    let i = (y * 260 + x) * 4;
    assert!(pixels[i] <= 4, "the section's last row doesn't show through its header at ({x}, {y}): {:?}", &pixels[i..i + 4]);
}
