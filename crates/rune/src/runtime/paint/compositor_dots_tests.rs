use crate::render::KIND_RECT;
use crate::{Color, Cx, CycleDot, El, Env, Runtime, ScrollSpec, Transition, col, el, row, text};

const STOPS: &[(f32, f32)] = &[(0.0, 0.2), (0.4, 1.0), (1.0, 0.2)];
const SIDE: f32 = 14.0;
const ROWS: usize = 12;

fn dots() -> &'static [CycleDot] {
    static DOTS: std::sync::OnceLock<Vec<CycleDot>> = std::sync::OnceLock::new();
    DOTS.get_or_init(|| {
        (0..9).map(|k| {
            let cycle = crate::Cycle { period: 1.8, phase: k as f32 / 9.0, stops: STOPS, still: 0.5, fps: 60.0 };
            CycleDot { rect: [(k % 3) as f32 * 0.375 + 0.0625, (k / 3) as f32 * 0.375 + 0.0625, 0.125, 0.125], radius: 0.24, cycle }
        }).collect()
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Wrap {
    Bare,
    Dim(f32),
    Rounded,
    Turned,
    Leaving { shown: bool },
    Cut { on: bool },
}

#[derive(Clone)]
struct Screen {
    spinning: bool,
    reduced: bool,
    covered: bool,
    ink: Color,
    wrap: Wrap,
}

impl Default for Screen {
    fn default() -> Self { Screen { spinning: true, reduced: false, covered: false, ink: Color::WHITE, wrap: Wrap::Bare } }
}

fn list(s: &Screen, cx: &mut Cx<Screen>) -> El {
    cx.reduced_motion(s.reduced);
    let rows = (0..ROWS).map(|i| {
        let lead = if i % 3 == 0 && s.spinning {
            el().key(format!("spin{i}")).size(SIDE, SIDE).pixel_snap(false).fill(s.ink).cycle_dots(dots())
        } else {
            el().size(SIDE, SIDE)
        };
        row().key(format!("row{i}")).w_full().h(30.0).gap(6.0)
            .child(lead)
            .child(text(format!("Row {i}")))
            .child(el().size(40.0, 20.0).fill(Color::WHITE.alpha(0.1)).child(text("Open")))
    });
    let list = col().key("list").w_full().h_full().scroll(ScrollSpec::default()).children(rows);
    let list = match s.wrap {
        Wrap::Bare => Some(list),
        Wrap::Dim(o) => Some(col().key("dim").w_full().h_full().opacity(o).child(list)),
        Wrap::Rounded => Some(col().key("round").w_full().h_full().clip_rounded(12.0).child(list)),
        Wrap::Turned => Some(col().key("turn").w_full().h_full().rotate(0.05).child(list)),
        Wrap::Cut { on } => {
            let (spinning, ink) = (s.spinning, s.ink);
            let rows = crate::memo("rows", (spinning, ink.r.to_bits()), move || list);
            let wrap = col().key("cut").w_full().h_full().child(rows);
            Some(if on { wrap.cutout_circle([280.0, 180.0], 4.0, 6.0) } else { wrap })
        }
        Wrap::Leaving { shown } => shown.then(|| col().key("page").w_full().h_full().transition(Transition::opacity()).child(list)),
    };
    let cover = s.covered.then(|| el().key("cover").absolute(0.0, 0.0).size(120.0, 40.0).fill(Color::BLACK));
    el().w_full().h_full().children(list).children(cover)
}

fn screen(s: Screen, on: bool) -> Runtime<Screen> {
    let mut rt = Runtime::new(s, list, (300.0, 200.0), Env::new(true, 2.0));
    rt.core_mut().paint.set_compositor_dots(on);
    rt.frame(0.0);
    for _ in 0..3 { rt.frame(1.0 / 60.0); }
    rt
}

fn dot_instances(rt: &Runtime<Screen>) -> usize {
    let side = dots()[0].rect[2] * SIDE * 2.0;
    rt.instances.iter().filter(|q| q.params[1] == KIND_RECT && (q.rect[2] - side).abs() < 1e-3 && (q.rect[3] - side).abs() < 1e-3).count()
}

fn draws(rt: &Runtime<Screen>) -> Vec<crate::compositor_dots::DotsDraw> { rt.core().paint.compositor_dots().draws().to_vec() }

fn rect_of(rt: &Runtime<Screen>, key: &str) -> [f32; 4] {
    let nodes = &rt.core().tree.nodes;
    let i = (0..nodes.len()).find(|&i| nodes[i].key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    rt.core().paint.drawn[i].map(|v| v * 2.0)
}

#[test]
fn a_spinner_core_animation_draws_leaves_no_dots_and_no_wake() {
    let (handed, painted) = (screen(Screen::default(), true), screen(Screen::default(), false));
    assert!(dot_instances(&painted) > 0 && painted.core().wake_deadline().is_some(), "a spinner Rune draws steps on a wake");
    assert_eq!(dot_instances(&handed), 0, "no dot instances for a handed-off spinner");
    assert_eq!(handed.core().wake_deadline(), None, "nothing wakes the window for it");
    let draws = draws(&handed);
    let shown: Vec<_> = (0..ROWS).step_by(3).filter(|i| painted.core().tree.nodes.iter().position(|n| n.key.as_deref() == Some(&format!("spin{i}"))).is_some_and(|k| painted.core().paint.seen[k])).collect();
    assert_eq!(draws.len(), shown.len(), "one draw per spinner on screen");
    for (draw, i) in draws.iter().zip(&shown) {
        let r = rect_of(&handed, &format!("spin{i}"));
        assert_eq!(draw.rect, r, "spin{i}'s draw is its rect");
        assert_eq!((draw.color, draw.opacity), (Color::WHITE, 1.0));
        assert!(std::ptr::eq(draw.dots, dots()));
    }
}

#[test]
fn reduced_motion_keeps_the_resting_pose_in_paint() {
    let rt = screen(Screen { reduced: true, ..Screen::default() }, true);
    assert!(draws(&rt).is_empty());
    assert!(dot_instances(&rt) > 0, "Rune draws the still pose");
}

#[test]
fn linear_blending_keeps_spinners_in_paint_where_their_translucent_dots_blend_as_rune_blends() {
    let mut rt = screen(Screen::default(), true);
    assert!(!draws(&rt).is_empty());
    rt.set_srgb_blend(false);
    for _ in 0..3 { rt.frame(1.0 / 60.0); }
    assert!(draws(&rt).is_empty());
    assert!(dot_instances(&rt) > 0 && rt.core().wake_deadline().is_some());
}

#[test]
fn a_spinner_scrolled_out_of_the_list_leaves_the_compositor() {
    let mut rt = screen(Screen::default(), true);
    let before = draws(&rt);
    rt.wheel(150.0, 100.0, -300.0);
    for _ in 0..60 { rt.frame(1.0 / 60.0); }
    let after = draws(&rt);
    assert!(!after.iter().any(|d| before.iter().any(|b| b.id == d.id && b.rect == d.rect)), "every spinner left on screen moved with the scroll");
    let viewport = [0.0, 0.0, 600.0, 400.0];
    for d in &after {
        let [x, y, w, h] = d.clip;
        assert!(w > 0.0 && h > 0.0 && x >= viewport[0] && y >= viewport[1] && x + w <= viewport[2] && y + h <= viewport[3], "{:?} is cut to the window", d.clip);
    }
    assert_eq!(dot_instances(&rt), 0);
    assert_eq!(rt.core().wake_deadline(), None);
}

#[test]
fn a_spinner_something_paints_over_goes_back_to_paint_until_it_is_uncovered() {
    let mut rt = screen(Screen::default(), true);
    let first = draws(&rt)[0].id;
    rt.update(|s, _| s.covered = true);
    rt.frame(1.0 / 60.0);
    assert!(!draws(&rt).iter().any(|d| d.id == first), "a covered spinner leaves the compositor at once");
    assert!(dot_instances(&rt) > 0, "and Rune draws it under the cover in that same frame");
    rt.frame(1.0 / 60.0);
    assert!(dot_instances(&rt) > 0, "and goes on drawing it");
    assert!(rt.core().wake_deadline().is_some(), "and steps its loop");
    rt.update(|s, _| s.covered = false);
    for _ in 0..60 { rt.frame(1.0 / 60.0); }
    assert!(draws(&rt).iter().any(|d| d.id == first), "uncovered, it goes back to the compositor");
    assert_eq!(dot_instances(&rt), 0);
    assert_eq!(rt.core().wake_deadline(), None);
}

#[test]
fn a_new_ink_and_a_removed_spinner_reach_the_draws() {
    let mut rt = screen(Screen::default(), true);
    let ink = Color { r: 0.2, g: 0.4, b: 0.9, a: 0.8 };
    rt.update(|s, _| s.ink = ink);
    for _ in 0..60 { rt.frame(1.0 / 60.0); }
    assert!(draws(&rt).iter().all(|d| d.color == ink), "the draws take the new ink");
    rt.update(|s, _| s.spinning = false);
    for _ in 0..60 { rt.frame(1.0 / 60.0); }
    assert!(draws(&rt).is_empty(), "a removed spinner has no draw");
}

#[test]
fn copied_rows_bring_their_spinners_draws_as_a_full_paint_lists_them() {
    let (mut copy, mut fresh) = (screen(Screen::default(), true), screen(Screen::default(), true));
    copy.core_mut().paint.keep.force_copy = true;
    for f in 0..3 {
        copy.core_mut().build();
        copy.core_mut().settle_compositor_dots();
        fresh.core_mut().paint.keep.off_once = true;
        fresh.core_mut().build();
        fresh.core_mut().settle_compositor_dots();
        assert_eq!(draws(&copy), draws(&fresh), "paint {f}: copied rows list what a full paint lists");
        assert_eq!(copy.core().motion.loop_wake(), None, "paint {f}: copied spinners arm no wake");
        let c = copy.core();
        let rows: Vec<usize> = (0..c.tree.nodes.len()).filter(|&i| c.tree.nodes[i].key.as_deref().is_some_and(|k| k.starts_with("spin"))).filter_map(|i| c.tree.nodes[i].parent).filter(|&r| c.paint.seen[r]).collect();
        assert!(rows.len() >= 2, "{} spinner rows on screen", rows.len());
        assert!(rows.iter().all(|&r| c.paint.keep.clean[r]), "paint {f}: rows holding a handed-off spinner are copied");
    }
    assert!(!draws(&copy).is_empty());
    for rt in [&mut copy, &mut fresh] { rt.wheel(150.0, 100.0, -40.0); }
    for f in 0..30 {
        copy.frame(1.0 / 60.0);
        fresh.core_mut().paint.keep.off_once = true;
        fresh.frame(1.0 / 60.0);
        assert_eq!(draws(&copy), draws(&fresh), "scroll frame {f}: shifted rows list what a full paint lists");
    }
}

fn spinner_count(rt: &Runtime<Screen>) -> usize {
    let c = rt.core();
    (0..c.tree.nodes.len()).filter(|&i| c.paint.seen[i] && c.tree.nodes[i].key.as_deref().is_some_and(|k| k.starts_with("spin"))).count()
}

#[test]
fn a_spinner_inside_a_layer_rune_composites_stays_in_paint() {
    for wrap in [Wrap::Dim(0.5), Wrap::Rounded, Wrap::Turned] {
        let rt = screen(Screen { wrap, ..Screen::default() }, true);
        assert!(spinner_count(&rt) > 0);
        assert!(draws(&rt).is_empty(), "Core Animation can't take the layer's opacity, rounded corners or turn");
        assert!(dot_instances(&rt) > 0 && rt.core().wake_deadline().is_some(), "Rune draws and steps the spinner");
    }
}

#[test]
fn a_leaving_page_fades_its_spinners_with_it() {
    let mut rt = screen(Screen { wrap: Wrap::Leaving { shown: true }, ..Screen::default() }, true);
    for _ in 0..60 { rt.frame(1.0 / 60.0); }
    let shown = draws(&rt).len();
    assert!(shown > 0, "at rest the page's spinners are Core Animation's");
    rt.update(|s, _| s.wrap = Wrap::Leaving { shown: false });
    rt.frame(1.0 / 60.0);
    assert!(spinner_count(&rt) > 0, "the page is still leaving");
    assert!(draws(&rt).is_empty(), "the leaving spinners go back to Rune in the frame the fade starts");
    assert!(dot_instances(&rt) > 0, "which draws them inside the fading page");
    for _ in 0..120 { rt.frame(1.0 / 60.0); }
    assert_eq!(spinner_count(&rt), 0);
    assert!(draws(&rt).is_empty());
}

#[test]
fn copied_rows_give_their_spinners_back_when_a_parent_starts_drawing_into_a_layer() {
    let mut rt = screen(Screen { wrap: Wrap::Cut { on: false }, ..Screen::default() }, true);
    rt.core_mut().paint.keep.force_copy = true;
    for _ in 0..3 { rt.frame(1.0 / 60.0); }
    assert!(!draws(&rt).is_empty(), "with no cutout the spinners are Core Animation's");
    rt.update(|s, _| s.wrap = Wrap::Cut { on: true });
    rt.frame(1.0 / 60.0);
    let c = rt.core();
    assert!((0..c.tree.nodes.len()).any(|i| c.paint.keep.clean[i] && c.tree.nodes[i].key.as_deref().is_some_and(|k| k.starts_with("row"))), "the rows are copied from the last paint");
    assert!(spinner_count(&rt) > 0);
    assert!(draws(&rt).is_empty(), "a parent's new layer takes its spinners back in that frame, copied rows or not");
    assert!(dot_instances(&rt) > 0, "Rune draws them inside it");
}
