use std::borrow::Cow;
use std::cell::Cell;

use rune::{Env, Runtime, col, text};

use super::*;

const TITLES: [&str; 8] = ["Onboarding guide", "Billing", "Release notes draft", "Bug triage", "Design review", "Quarterly plan", "Build the release", "Roadmap"];

#[derive(Clone, Copy, PartialEq)]
enum Build {
    Eager,
    Lazy,
    LazyTitled,
}

struct App {
    scale: f32,
    viewport: f32,
    tabs: usize,
    build: Build,
    probe: Option<&'static str>,
    hover_none: bool,
    drag: TabDragState,
    moves: Vec<(usize, usize)>,
    titles_read: Cell<usize>,
}

fn app(scale: f32, viewport: f32) -> App {
    App { scale, viewport, tabs: TITLES.len(), build: Build::Eager, probe: None, hover_none: false, drag: TabDragState::default(), moves: Vec::new(), titles_read: Cell::new(0) }
}

fn view(s: &App, _: &mut rune::Cx<App>) -> El {
    let k = Kit::neutral(true).with_text_scale(s.scale);
    if let Some(title) = s.probe {
        let font = rune::TextStyle { weight: k.ty.ui_medium.weight, tracking: 0.0, ..k.ty.ui_compact };
        return col().items_start().child(text(title).key("probe").font(font));
    }
    let status = s.hover_none.then_some(TabItemStatus::Unread);
    let item = move |i: usize| TabItem::new(format!("t{i}"), TITLES[i]).status(status);
    let mut strip = TabStrip::<App>::new("strip", TabOrientation::Horizontal);
    strip = match s.build {
        Build::Eager => strip.tabs((0..s.tabs).map(item)),
        Build::Lazy | Build::LazyTitled => {
            let slots = (0..s.tabs).map(|i| TabSlot { id: Cow::Owned(format!("t{i}")), pinned: false, two_line: false, keep: false }).collect();
            strip.lazy_tabs(slots, item)
        }
    };
    if s.build == Build::LazyTitled {
        let read = &s.titles_read;
        strip = strip.lazy_titles(move |i| {
            read.set(read.get() + 1);
            Cow::Borrowed(TITLES[i])
        });
    }
    if s.hover_none {
        strip = strip.hover_none(true).on_close(|_: &mut App, _, _| {});
    }
    let strip = strip
        .active(Some("t0"))
        .viewport_width(Some(s.viewport))
        .drag_state(&s.drag, |s: &mut App| &mut s.drag)
        .on_select(|_: &mut App, _, _| {})
        .on_reorder(|s: &mut App, r, _| s.moves.push((r.from, r.to)))
        .build(&k);
    col().w(s.viewport).child(strip)
}

fn lay_out(state: App) -> Runtime<App> {
    let viewport = state.viewport;
    let mut rt = Runtime::new(state, view, (viewport, 200.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn natural(scale: f32, title: &'static str) -> f32 {
    let rt = lay_out(App { probe: Some(title), ..app(scale, 2000.0) });
    rect(&rt, "probe")[2]
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

fn widths(rt: &Runtime<App>, tabs: usize) -> Vec<f32> {
    (0..tabs).map(|i| rect(rt, &format!("t-t{i}"))[2]).collect()
}

#[test]
fn a_scrolling_strip_shows_each_short_title_whole_clear_of_its_fade_and_close_slot() {
    for (scale, hover_none) in [(1.0, false), (2.5, false), (1.0, true), (2.5, true)] {
        let rt = lay_out(App { hover_none, ..app(scale, 400.0) });
        let els = rt.elements();
        let (viewport, list) = (rect(&rt, "strip-scroll"), rect(&rt, "strip-list"));
        assert!(list[2] > viewport[2], "{scale}: the strip scrolls");
        for (i, title) in TABS_TO_READ {
            let tab = els.iter().find(|e| e.key.as_deref() == Some(&format!("t-t{i}"))).expect("the tab");
            let inside = format!("{}/", tab.path);
            let words = els.iter().find(|e| e.key.as_deref() == Some("title") && e.path.starts_with(&inside)).expect("its title");
            let label = els.iter().find(|e| e.key.as_deref() == Some("label") && e.path.starts_with(&inside)).expect("its label");
            let slot = 4.0 + 20.0 * scale * if hover_none { 2.0 } else { 1.0 };
            let clear = tab.rect[0] + tab.rect[2] - slot - 16.0 - words.rect[0];
            assert!(!label.text_cut, "{scale}, hover_none {hover_none}: {title:?} is cut");
            assert!(clear >= natural(scale, title) - 0.5, "{scale}, hover_none {hover_none}: {title:?} has {clear} clear of the fade and slot, of the {} it takes", natural(scale, title));
            assert!(tab.rect[2] < 224.0 * scale, "{scale}: {title:?} takes only what it needs, not {}", tab.rect[2]);
        }
    }
}

const TABS_TO_READ: [(usize, &str); 3] = [(1, "Billing"), (3, "Bug triage"), (4, "Design review")];

#[test]
fn a_long_title_stops_at_the_policy_maximum_and_short_ones_at_the_floor() {
    for scale in [1.0, 2.5] {
        let rt = lay_out(app(scale, 400.0));
        for w in widths(&rt, TITLES.len()) {
            assert!(w >= TabOverflow::TITLE_FLOOR * scale - 0.5 && w <= 224.0 * scale + 0.5, "{scale}: a {w} point tab");
        }
    }
}

#[test]
fn a_strip_that_fits_shares_its_width_equally_whatever_the_titles() {
    let rt = lay_out(App { tabs: 3, ..app(1.0, 600.0) });
    let share = (600.0 - 2.0 * 6.0) / 3.0;
    for w in widths(&rt, 3) {
        assert!((w - share).abs() < 0.5, "a {w} point tab, not {share}");
    }
}

#[test]
fn a_lazy_strip_sizes_its_tabs_by_title_only_when_given_its_titles() {
    for (scale, hover_none) in [(1.0, false), (2.5, false), (1.0, true), (2.5, true)] {
        let eager = widths(&lay_out(App { hover_none, ..app(scale, 400.0) }), TITLES.len());
        let titled = widths(&lay_out(App { build: Build::LazyTitled, hover_none, ..app(scale, 400.0) }), TITLES.len());
        assert_eq!(titled, eager, "{scale}, hover_none {hover_none}: lazy titles size the tabs as an eager strip whose tabs all show a status");
    }
    for scale in [1.0, 2.5] {
        let floor = widths(&lay_out(App { build: Build::Lazy, ..app(scale, 400.0) }), TITLES.len());
        for w in floor {
            assert!((w - TabOverflow::TITLE_FLOOR * scale).abs() < 0.5, "{scale}: without titles a lazy tab stays at the floor, not {w}");
        }
    }
}

#[test]
fn a_reorder_passes_a_wide_tab_at_its_own_middle() {
    let drag = |by: f32| {
        let mut rt = lay_out(app(1.0, 400.0));
        let (wide, narrow) = (rect(&rt, "t-t0"), rect(&rt, "t-t1"));
        assert!(wide[2] > narrow[2] * 1.4, "the first tab {} is wider than the second {}", wide[2], narrow[2]);
        let (x, y) = (narrow[0] + narrow[2] / 2.0, narrow[1] + narrow[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        for step in [0.25, 0.5, 1.0] {
            rt.pointer_move(x - by * wide[2] * step, y);
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_up(x - by * wide[2], y);
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        rt.state.moves.clone()
    };
    assert_eq!(drag(0.4), [], "short of the wide tab's middle the narrow tab stays");
    assert_eq!(drag(0.7), [(1, 0)], "past it the narrow tab takes its place");
}

#[test]
fn a_lazy_strip_reads_its_titles_only_when_crowded() {
    let fits = lay_out(App { build: Build::LazyTitled, tabs: 3, ..app(1.0, 900.0) });
    assert_eq!(fits.state.titles_read.get(), 0, "a strip that shares its width reads no titles");
    let crowded = lay_out(App { build: Build::LazyTitled, ..app(1.0, 400.0) });
    let (reads, builds) = (crowded.state.titles_read.get(), TITLES.len());
    assert!(reads >= builds && reads.is_multiple_of(builds), "a crowded strip reads each title once a build: {reads}");
}
